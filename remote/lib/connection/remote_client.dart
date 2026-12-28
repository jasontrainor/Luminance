import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math';

import 'package:flutter/foundation.dart';

import '../protocol/messages.dart';
import 'endpoint.dart';
import 'store.dart';

typedef WebSocketConnector = Future<WebSocket> Function(Uri uri);

Future<WebSocket> _defaultConnector(Uri uri) =>
    WebSocket.connect(uri.toString());

enum ConnectionPhase {
  /// No desktop chosen, or the user disconnected.
  idle,

  /// First attempt to reach the desktop.
  connecting,

  /// Connected, but this phone isn't paired yet (PIN flow).
  pairing,

  /// Connected and paired: commands work.
  connected,

  /// Lost the connection (or couldn't reach it); retrying with backoff.
  reconnecting,

  /// App is in the background; the socket is closed on purpose.
  paused,
}

enum PairingStep {
  /// Not pairing.
  none,

  /// pair_request sent, waiting for pair_prompt.
  requesting,

  /// The PIN is on the TV; waiting for the user to type it.
  enterPin,

  /// pair_confirm sent, waiting for paired / bad_pin.
  checking,
}

class NotConnectedException implements Exception {
  @override
  String toString() => 'Not connected to the desktop';
}

/// An `error` reply to a request (browse) from the desktop.
class RemoteRequestException implements Exception {
  RemoteRequestException(this.error);
  final ErrorMessage error;
  @override
  String toString() => error.message.isEmpty ? error.code : error.message;
}

/// WebSocket client for one desktop: handshake, pairing, keep-alive,
/// reconnect with backoff, state tracking and browse request correlation.
class RemoteClient extends ChangeNotifier {
  RemoteClient({
    required this.store,
    required this.deviceName,
    WebSocketConnector? connector,
    this.pingInterval = const Duration(seconds: 15),
    this.silenceTimeout = const Duration(seconds: 45),
    this.connectTimeout = const Duration(seconds: 6),
    this.requestTimeout = const Duration(seconds: 15),
    this.backoffBase = const Duration(milliseconds: 500),
    this.backoffMax = const Duration(seconds: 10),
  }) : _connector = connector ?? _defaultConnector;

  final RemoteStore store;
  final String deviceName;
  final WebSocketConnector _connector;
  final Duration pingInterval;
  final Duration silenceTimeout;
  final Duration connectTimeout;
  final Duration requestTimeout;
  final Duration backoffBase;
  final Duration backoffMax;

  // ------------------------------------------------------------ public state

  DesktopEndpoint? get endpoint => _endpoint;
  ConnectionPhase get phase => _phase;
  PairingStep get pairingStep => _pairingStep;

  /// Last bad_pin / pairing_locked message, shown under the PIN entry.
  String? get pairingError => _pairingError;
  bool get pairingLocked => _pairingLocked;

  /// Why the last connection attempt failed (for the reconnecting banner).
  String? get lastError => _lastError;

  /// Number of failed attempts since the last good connection.
  int get reconnectAttempt => _attempt;

  /// When the next reconnect attempt is due (null if none scheduled).
  DateTime? get nextRetryAt => _nextRetryAt;

  /// Name from `welcome`, falling back to the endpoint's name.
  String get desktopName => _welcomeName ?? _endpoint?.displayName ?? 'Desktop';

  bool get isConnected => _phase == ConnectionPhase.connected;

  /// Latest `state` from the desktop (kept while reconnecting).
  final ValueNotifier<DesktopState?> state = ValueNotifier(null);

  /// Errors from the desktop that aren't tied to a request or pairing.
  Stream<ErrorMessage> get errors => _errors.stream;

  /// Every message received (for tests and debugging).
  Stream<Message> get messages => _messages.stream;

  /// The pairing token for the current desktop (for /image URLs).
  String? get token => _token;

  // ------------------------------------------------------------ internals

  DesktopEndpoint? _endpoint;
  ConnectionPhase _phase = ConnectionPhase.idle;
  PairingStep _pairingStep = PairingStep.none;
  String? _pairingError;
  bool _pairingLocked = false;
  String? _lastError;
  String? _welcomeName;
  String? _token;
  String? _sentToken;
  int _attempt = 0;
  DateTime? _nextRetryAt;

  WebSocket? _ws;
  StreamSubscription<dynamic>? _sub;
  int _gen = 0;
  Timer? _retryTimer;
  Timer? _pingTimer;
  Timer? _watchdog;
  DateTime _lastRx = DateTime.now();
  int _nextRequestId = 0;
  final Map<String, Completer<Message>> _pending = {};
  final StreamController<ErrorMessage> _errors = StreamController.broadcast();
  final StreamController<Message> _messages = StreamController.broadcast();
  final Random _rng = Random();
  bool _disposed = false;

  /// Whether `welcome` arrived on the current socket.
  bool _welcomed = false;

  int? _volumeGuess;
  DateTime _volumeGuessAt = DateTime.fromMillisecondsSinceEpoch(0);

  // ------------------------------------------------------------ lifecycle

  /// Connects to [desktop] (remembering it as the last desktop) and keeps the
  /// connection up until [disconnect] is called.
  Future<void> connect(DesktopEndpoint desktop) async {
    _closeSocket();
    _cancelRetry();
    _endpoint = desktop;
    _welcomeName = null;
    _token = null;
    _attempt = 0;
    _lastError = null;
    _resetPairing();
    state.value = null;
    await store.saveLastDesktop(desktop);
    _setPhase(ConnectionPhase.connecting);
    await _open();
  }

  /// Stops talking to the desktop and forgets it as the last desktop.
  Future<void> disconnect({bool forget = true}) async {
    _closeSocket();
    _cancelRetry();
    _failPending(NotConnectedException());
    if (forget) {
      _endpoint = null;
      await store.saveLastDesktop(null);
    }
    state.value = null;
    _resetPairing();
    _setPhase(ConnectionPhase.idle);
  }

  /// Forgets the pairing token for the current desktop and pairs again.
  Future<void> unpair() async {
    final ep = _endpoint;
    if (ep == null) return;
    await store.clearToken(ep);
    _token = null;
    await connect(ep);
  }

  /// Discovery found the current desktop (same id) at a different address,
  /// e.g. after a DHCP change. Switches to it if we're not connected.
  void updateAddress(DesktopEndpoint found) {
    final ep = _endpoint;
    if (ep == null || ep.id == null || ep.id!.isEmpty || found.id != ep.id) {
      return;
    }
    if (found.address == ep.address) return;
    if (_phase == ConnectionPhase.connected ||
        _phase == ConnectionPhase.pairing) {
      return;
    }
    _endpoint = DesktopEndpoint(
      host: found.host,
      port: found.port,
      id: ep.id,
      name: ep.name ?? found.name,
    );
    unawaited(store.saveLastDesktop(_endpoint));
    if (_phase == ConnectionPhase.connecting ||
        _phase == ConnectionPhase.reconnecting) {
      _closeSocket();
      _cancelRetry();
      notifyListeners();
      _open();
    }
  }

  /// App went to the background: close the socket, stop retrying.
  void pause() {
    if (_endpoint == null || _phase == ConnectionPhase.idle) return;
    _closeSocket();
    _cancelRetry();
    _failPending(NotConnectedException());
    _setPhase(ConnectionPhase.paused);
  }

  /// App came back: reconnect right away.
  void resume() {
    if (_endpoint == null) return;
    if (_phase == ConnectionPhase.paused ||
        _phase == ConnectionPhase.reconnecting) {
      retryNow();
    }
  }

  /// Skips the backoff wait and tries again now.
  void retryNow() {
    if (_endpoint == null) return;
    if (_phase == ConnectionPhase.connected ||
        _phase == ConnectionPhase.pairing) {
      return;
    }
    _cancelRetry();
    _setPhase(
      _attempt == 0 && state.value == null
          ? ConnectionPhase.connecting
          : ConnectionPhase.reconnecting,
    );
    _open();
  }

  @override
  void dispose() {
    _disposed = true;
    _closeSocket();
    _cancelRetry();
    _failPending(NotConnectedException());
    _errors.close();
    _messages.close();
    state.dispose();
    super.dispose();
  }

  Future<void> _open() async {
    final ep = _endpoint;
    if (ep == null) return;
    final gen = ++_gen;
    _nextRetryAt = null;
    WebSocket ws;
    try {
      ws = await _connector(ep.wsUri).timeout(connectTimeout);
    } catch (e) {
      if (gen != _gen || _disposed) return;
      _lastError = _describe(e);
      _scheduleReconnect();
      return;
    }
    if (gen != _gen || _disposed) {
      unawaited(ws.close());
      return;
    }
    _ws = ws;
    _welcomed = false;
    _lastRx = DateTime.now();
    _sub = ws.listen(
      (data) => _onFrame(gen, data),
      onDone: () => _onClosed(gen, 'Connection closed'),
      onError: (Object e) => _onClosed(gen, _describe(e)),
      cancelOnError: true,
    );
    final token = await store.token(ep);
    if (gen != _gen) return;
    _sentToken = token;
    _token = token;
    final deviceId = await store.deviceId();
    if (gen != _gen) return;
    _sendRaw(Hello(deviceId: deviceId, deviceName: deviceName, token: token));
    _startKeepAlive(gen);
  }

  void _startKeepAlive(int gen) {
    _pingTimer?.cancel();
    _watchdog?.cancel();
    _pingTimer = Timer.periodic(pingInterval, (_) {
      if (gen == _gen) _sendRaw(const Ping());
    });
    final checkEvery = Duration(
      microseconds: max(
        min(silenceTimeout.inMicroseconds, connectTimeout.inMicroseconds) ~/ 4,
        1000,
      ),
    );
    final helloAt = DateTime.now();
    _watchdog = Timer.periodic(checkEvery, (_) {
      if (gen != _gen) return;
      final now = DateTime.now();
      if (now.difference(_lastRx) > silenceTimeout) {
        _onClosed(gen, 'No reply from the desktop');
      } else if (!_welcomed && now.difference(helloAt) > connectTimeout) {
        // Socket is up but the handshake never finished.
        _onClosed(gen, 'No answer to hello');
      }
    });
  }

  void _onClosed(int gen, String reason) {
    if (gen != _gen || _disposed) return;
    _closeSocket();
    _failPending(NotConnectedException());
    _lastError = reason;
    _scheduleReconnect();
  }

  void _scheduleReconnect() {
    if (_endpoint == null || _disposed) return;
    _attempt++;
    final exp = backoffBase.inMilliseconds * pow(2, min(_attempt - 1, 10));
    final capped = min(exp.toDouble(), backoffMax.inMilliseconds.toDouble());
    final jitter = capped * 0.2 * _rng.nextDouble();
    final delay = Duration(milliseconds: (capped + jitter).round());
    _nextRetryAt = DateTime.now().add(delay);
    _pairingStep = PairingStep.none;
    _setPhase(ConnectionPhase.reconnecting);
    _retryTimer?.cancel();
    _retryTimer = Timer(delay, _open);
  }

  void _cancelRetry() {
    _retryTimer?.cancel();
    _retryTimer = null;
    _nextRetryAt = null;
  }

  void _closeSocket() {
    _gen++;
    _pingTimer?.cancel();
    _watchdog?.cancel();
    _pingTimer = null;
    _watchdog = null;
    _sub?.cancel();
    _sub = null;
    final ws = _ws;
    _ws = null;
    if (ws != null) unawaited(ws.close().catchError((_) {}));
  }

  void _failPending(Object error) {
    final pending = Map.of(_pending);
    _pending.clear();
    for (final c in pending.values) {
      if (!c.isCompleted) c.completeError(error);
    }
  }

  void _resetPairing() {
    _pairingStep = PairingStep.none;
    _pairingError = null;
    _pairingLocked = false;
  }

  void _setPhase(ConnectionPhase p) {
    _phase = p;
    if (!_disposed) notifyListeners();
  }

  static String _describe(Object e) {
    if (e is TimeoutException) return 'Timed out';
    if (e is SocketException) {
      return e.osError?.message.isNotEmpty == true
          ? e.osError!.message
          : e.message;
    }
    if (e is WebSocketException) return e.message;
    if (e is HttpException) return e.message;
    return e.toString();
  }

  // ------------------------------------------------------------ receiving

  void _onFrame(int gen, dynamic data) {
    if (gen != _gen) return;
    _lastRx = DateTime.now();
    if (data is! String) return;
    Message msg;
    try {
      msg = Message.fromJson(jsonDecode(data));
    } catch (e) {
      debugPrint('remote: bad frame ($e): $data');
      return;
    }
    if (!_messages.isClosed) _messages.add(msg);
    switch (msg) {
      case Welcome():
        _onWelcome(msg);
      case PairPrompt():
        _pairingStep = PairingStep.enterPin;
        _setPhase(ConnectionPhase.pairing);
      case Paired():
        _token = msg.token;
        final ep = _endpoint;
        if (ep != null) unawaited(store.saveToken(ep, msg.token));
        _resetPairing();
        _attempt = 0;
        _setPhase(ConnectionPhase.connected);
      case DesktopState():
        _onState(msg);
      case BrowseResult():
        _pending.remove(msg.requestId)?.complete(msg);
      case DetailsResult():
        _pending.remove(msg.requestId)?.complete(msg);
      case SettingsResult():
        _pending.remove(msg.requestId)?.complete(msg);
      case PlaybackInfoResult():
        _pending.remove(msg.requestId)?.complete(msg);
      case SoundResult():
        _pending.remove(msg.requestId)?.complete(msg);
      case ProfileImageResult():
        _pending.remove(msg.requestId)?.complete(msg);
      case ErrorMessage():
        _onError(msg);
      case Pong():
        break;
      default:
        break;
    }
  }

  void _onWelcome(Welcome w) {
    _welcomed = true;
    _welcomeName = w.name.isEmpty ? null : w.name;
    _attempt = 0;
    _lastError = null;
    final ep = _endpoint;
    if (ep != null && _welcomeName != null && ep.name != _welcomeName) {
      _endpoint = ep.copyWith(name: _welcomeName);
      unawaited(store.saveLastDesktop(_endpoint));
    }
    if (w.paired) {
      _resetPairing();
      _setPhase(ConnectionPhase.connected);
    } else {
      // A token we sent was refused: it was revoked on the desktop.
      if (_sentToken != null && ep != null) {
        unawaited(store.clearToken(ep));
        _sentToken = null;
        _token = null;
      }
      _setPhase(ConnectionPhase.pairing);
      requestPairing();
    }
  }

  void _onState(DesktopState s) {
    final np = s.nowPlaying;
    if (np != null &&
        DateTime.now().difference(_volumeGuessAt) >
            const Duration(milliseconds: 1500)) {
      _volumeGuess = null;
    }
    state.value = s;
  }

  void _onError(ErrorMessage e) {
    final rid = e.requestId;
    if (rid != null && _pending.containsKey(rid)) {
      _pending.remove(rid)!.completeError(RemoteRequestException(e));
      return;
    }
    switch (e.code) {
      case ErrorCodes.badPin:
        _pairingStep = PairingStep.enterPin;
        _pairingError = e.message.isEmpty ? 'Wrong PIN' : e.message;
        _pairingLocked = false;
        notifyListeners();
      case ErrorCodes.pairingLocked:
        _pairingStep = PairingStep.enterPin;
        _pairingError = e.message.isEmpty
            ? 'Too many tries. A new PIN is on the TV.'
            : e.message;
        _pairingLocked = true;
        notifyListeners();
      case ErrorCodes.notPaired:
        // Token revoked while connected: start pairing again.
        final ep = _endpoint;
        if (ep != null) unawaited(store.clearToken(ep));
        _token = null;
        if (_phase == ConnectionPhase.connected) {
          _setPhase(ConnectionPhase.pairing);
          requestPairing();
        }
      default:
        if (!_errors.isClosed) _errors.add(e);
    }
  }

  // ------------------------------------------------------------ sending

  bool _sendRaw(Message m) {
    final ws = _ws;
    if (ws == null || ws.readyState != WebSocket.open) return false;
    try {
      ws.add(jsonEncode(m.toJson()));
      return true;
    } catch (_) {
      return false;
    }
  }

  /// Sends a command. Returns false if not connected and paired.
  bool send(Message m) {
    if (_phase != ConnectionPhase.connected) return false;
    return _sendRaw(m);
  }

  void requestPairing() {
    if (_ws == null) return;
    _pairingStep = PairingStep.requesting;
    _pairingError = null;
    _pairingLocked = false;
    notifyListeners();
    _sendRaw(const PairRequest());
  }

  void confirmPin(String pin) {
    if (_ws == null) return;
    _pairingStep = PairingStep.checking;
    _pairingError = null;
    notifyListeners();
    _sendRaw(PairConfirm(pin: pin));
  }

  /// Sends a `browse` and waits for the matching `browse_result`.
  Future<BrowseResult> browse(
    BrowsePath path, {
    String? parentId,
    int? start,
    int? limit,
    String? search,
    String? sort,
    bool? descending,
    String? filter,
    bool? letters,
  }) => _request<BrowseResult>(
    (id) => Browse(
      requestId: id,
      path: path,
      parentId: parentId,
      start: start,
      limit: limit,
      search: search,
      sort: sort,
      descending: descending,
      filter: filter,
      letters: letters,
    ),
  );

  final Map<String, Future<ItemDetails>> _details = {};

  /// An item's cast, crew and links (`details`), kept for the session.
  Future<ItemDetails> details(String itemId) {
    final f = _details[itemId] ??= _request<DetailsResult>(
      (id) => DetailsRequest(requestId: id, itemId: itemId),
    ).then((r) => r.item);
    // A failure isn't kept: the next look asks again.
    unawaited(
      f.then<void>((_) {}, onError: (Object _) => _details.remove(itemId)),
    );
    return f;
  }

  /// Marks an item watched / unwatched or a favourite, and gives its details as they are
  /// after. Replaces the kept details.
  Future<ItemDetails> markItem(String itemId, {bool? played, bool? favorite}) {
    final f = _request<DetailsResult>(
      (id) => DetailsRequest(
        requestId: id,
        itemId: itemId,
        played: played,
        favorite: favorite,
      ),
    ).then((r) => r.item);
    _details[itemId] = f;
    unawaited(
      f.then<void>((_) {}, onError: (Object _) => _details.remove(itemId)),
    );
    return f;
  }

  /// Forgets kept details, so the next look asks again (after playing, say).
  void forgetDetails(String itemId) => _details.remove(itemId);

  /// A page of the desktop's settings (`top` when [page] is null).
  Future<SettingsPage> settings([String? page]) => _request<SettingsResult>(
    (id) => SettingsRequest(requestId: id, page: page),
  ).then((r) => r.page);

  /// Changes a setting; gives the page as it is after.
  Future<SettingsPage> changeSetting(String page, String id, [String? value]) =>
      _request<SettingsResult>(
        (rid) =>
            SettingsChange(requestId: rid, page: page, id: id, value: value),
      ).then((r) => r.page);

  /// Technical details of what's playing on the desktop.
  Future<PlaybackInfo> playbackInfo() =>
      _request<PlaybackInfoResult>((id) => PlaybackInfoRequest(requestId: id))
          .then((r) => r.info);

  /// The Custom sound's controls and the TV's loudness meters.
  Future<SoundPage> sound() =>
      _request<SoundResult>((id) => SoundRequest(requestId: id))
          .then((r) => r.sound);

  /// Changes Custom sound values (id → value) and makes Custom the sound in
  /// use; [reset] (a section or `all`) restores defaults first.
  Future<SoundPage> setSound(
    Map<String, double> values, {
    String? reset,
    String? profile,
    String? action,
    String? name,
    bool? bypass,
  }) => _request<SoundResult>(
    (id) => SetSound(
      requestId: id,
      values: values,
      reset: reset,
      profile: profile,
      action: action,
      name: name,
      bypass: bypass,
    ),
  ).then((r) => r.sound);

  /// Sets the profile picture of the account signed in on the desktop. Gives
  /// the desktop's message ("Profile picture changed for …").
  Future<String> setProfileImage(String base64Data, String contentType) =>
      _request<ProfileImageResult>(
        (id) => SetProfileImage(
          requestId: id,
          data: base64Data,
          contentType: contentType,
        ),
      ).then((r) => r.message);

  /// Sends a request and waits for the reply with the same `request_id`.
  Future<T> _request<T extends Message>(Message Function(String id) build) {
    if (_phase != ConnectionPhase.connected) {
      return Future.error(NotConnectedException());
    }
    final id = 'r${++_nextRequestId}';
    final c = Completer<Message>();
    _pending[id] = c;
    if (!_sendRaw(build(id))) {
      _pending.remove(id);
      return Future.error(NotConnectedException());
    }
    return c.future
        .timeout(
          requestTimeout,
          onTimeout: () {
            _pending.remove(id);
            throw TimeoutException(
              'The desktop didn\'t answer',
              requestTimeout,
            );
          },
        )
        .then((m) => m as T);
  }

  // ------------------------------------------------------------ commands

  bool nav(NavAction a) => send(Nav(a));
  bool text(String t, {bool submit = false}) =>
      send(TextInput(t, submit: submit));
  bool playback(PlaybackAction a, [double? value]) =>
      send(Playback(a, value: value));
  bool playItem(String itemId, {required bool resume}) =>
      send(PlayItem(itemId: itemId, resume: resume));

  bool playPause() {
    _optimistic((np) => np.copyWith(paused: !np.paused));
    return playback(PlaybackAction.playPause);
  }

  bool seekRelative(double seconds) {
    _optimistic(
      (np) => np.copyWith(
        position: (np.position + seconds).clamp(0, max(np.duration, 0)),
      ),
    );
    return playback(PlaybackAction.seekRelative, seconds);
  }

  bool seekAbsolute(double seconds) {
    _optimistic((np) => np.copyWith(position: seconds));
    return playback(PlaybackAction.seekAbsolute, seconds);
  }

  /// Current volume as best we know it: a recent local change wins over the
  /// last state, so quick repeated presses add up.
  int get volume => _volumeGuess ?? state.value?.nowPlaying?.volume ?? 100;

  bool setVolume(int level) {
    final l = level.clamp(0, 100);
    _volumeGuess = l;
    _volumeGuessAt = DateTime.now();
    _optimistic((np) => np.copyWith(volume: l));
    return send(SetVolume(l));
  }

  bool changeVolume(int delta) => setVolume(volume + delta);

  bool get muted => state.value?.nowPlaying?.muted ?? false;

  bool setMuted(bool m) {
    _optimistic((np) => np.copyWith(muted: m));
    return send(SetMute(m));
  }

  bool toggleMute() => setMuted(!muted);

  bool setAudioPreset(AudioPreset p) {
    _optimistic((np) => np.copyWith(audioPreset: p));
    return send(SetAudioPreset(p));
  }

  bool setAudioTrack(int index) => send(SetAudioTrack(index));
  bool setSubtitleTrack(int? index) => send(SetSubtitleTrack(index));
  bool requestState() => send(const GetState());

  void _optimistic(NowPlaying Function(NowPlaying) f) {
    if (_phase != ConnectionPhase.connected) return;
    final s = state.value;
    final np = s?.nowPlaying;
    if (s == null || np == null) return;
    state.value = DesktopState(
      screen: s.screen,
      nowPlaying: f(np),
      textField: s.textField,
    );
  }

  // ------------------------------------------------------------ images

  /// URL of an item image served by the desktop, or null before pairing.
  String? imageUrl(String itemId, {String type = 'Primary', int width = 400}) {
    final ep = _endpoint;
    final t = _token;
    if (ep == null || t == null) return null;
    return ep.httpBase
        .replace(
          path: '/image/$itemId',
          queryParameters: {'type': type, 'w': '$width', 'token': t},
        )
        .toString();
  }

  /// Cache key for an image that doesn't change when the token does.
  String imageCacheKey(
    String itemId, {
    String type = 'Primary',
    int width = 400,
  }) => '${_endpoint?.storageKey}/$itemId/$type/$width';
}
