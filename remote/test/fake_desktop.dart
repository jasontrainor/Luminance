import 'dart:async';
import 'dart:convert';
import 'dart:io';

/// In-process stand-in for the desktop's remote server (dart:io HttpServer +
/// WebSocket), speaking protocol v1. Tests can inspect what it received and
/// push messages to the connected remote.
class FakeDesktop {
  FakeDesktop({this.pin = '1234', this.name = 'Test TV', this.maxTries = 5});

  final String pin;
  final String name;
  final int maxTries;

  /// Tokens the desktop accepts.
  final Set<String> tokens = {};

  /// Every frame received, decoded, across connections.
  final List<Map<String, dynamic>> received = [];

  /// Number of WebSocket connections accepted.
  int connections = 0;

  /// When true, the server stops answering anything (to test the watchdog).
  bool silent = false;

  /// When false, the server doesn't answer browse (tests send replies by hand).
  bool autoBrowse = true;

  /// Builds the browse_result body (without type/request_id) for a request.
  Map<String, dynamic> Function(Map<String, dynamic> request)? onBrowse;

  /// Sent after pairing / welcome paired.
  Map<String, dynamic> stateMsg = {
    'type': 'state',
    'screen': 'home',
    'now_playing': null,
  };

  HttpServer? _server;
  WebSocket? socket;
  int _tries = 0;
  int _tokenSeq = 0;
  final _rx = StreamController<Map<String, dynamic>>.broadcast();

  Stream<Map<String, dynamic>> get frames => _rx.stream;
  int get port => _server!.port;

  Future<void> start({int port = 0}) async {
    _server = await HttpServer.bind(InternetAddress.loopbackIPv4, port);
    _server!.listen((req) async {
      if (req.uri.path != '/ws' ||
          !WebSocketTransformer.isUpgradeRequest(req)) {
        req.response.statusCode = 404;
        await req.response.close();
        return;
      }
      final ws = await WebSocketTransformer.upgrade(req);
      connections++;
      socket = ws;
      var paired = false;
      ws.listen(
        (data) {
          final m = jsonDecode(data as String) as Map<String, dynamic>;
          received.add(m);
          _rx.add(m);
          if (silent) return;
          switch (m['type']) {
            case 'hello':
              final t = m['token'];
              paired = t is String && tokens.contains(t);
              send(ws, {
                'type': 'welcome',
                'proto': 1,
                'name': name,
                'paired': paired,
              });
              if (paired) send(ws, stateMsg);
            case 'pair_request':
              _tries = 0;
              send(ws, {'type': 'pair_prompt'});
            case 'pair_confirm':
              if (m['pin'] == pin) {
                final token =
                    'tok${++_tokenSeq}-abcdefghijklmnopqrstuvwxyz0123';
                tokens.add(token);
                paired = true;
                send(ws, {'type': 'paired', 'token': token});
                send(ws, stateMsg);
              } else if (++_tries >= maxTries) {
                _tries = 0;
                send(ws, {
                  'type': 'error',
                  'code': 'pairing_locked',
                  'message': 'Too many tries, new PIN shown',
                  'request_id': null,
                });
              } else {
                send(ws, {
                  'type': 'error',
                  'code': 'bad_pin',
                  'message': 'Wrong PIN, ${maxTries - _tries} tries left',
                  'request_id': null,
                });
              }
            case 'ping':
              send(ws, {'type': 'pong'});
            case 'get_state':
              if (paired) send(ws, stateMsg);
            case 'settings':
            case 'settings_change':
              // The shared example page, whatever was asked.
              final page = jsonDecode(
                File('../protocol/examples/settings_result.json')
                    .readAsStringSync(),
              ) as Map<String, dynamic>;
              page['request_id'] = m['request_id'];
              page['id'] = m['page'] ?? 'top';
              send(ws, page);
            case 'sound':
            case 'set_sound':
              // The shared example plus an equalizer, with any values set.
              final page = jsonDecode(
                File('../protocol/examples/sound_result.json')
                    .readAsStringSync(),
              ) as Map<String, dynamic>;
              page['request_id'] = m['request_id'];
              final controls = page['controls'] as List;
              controls.add({
                ...controls.first as Map<String, dynamic>,
                'id': 'eq',
                'section': 'Equalizer',
                'label': 'Equalizer',
                'value': 1,
                'display': 'On',
              });
              for (final f in [
                '31',
                '63',
                '125',
                '250',
                '500',
                '1k',
                '2k',
                '4k',
                '8k',
                '16k',
              ]) {
                controls.add({
                  ...controls[1] as Map<String, dynamic>,
                  'id': 'eq-$f',
                  'section': 'Equalizer',
                  'label': f.endsWith('k')
                      ? '${f.replaceAll('k', '')} kHz'
                      : '$f Hz',
                  'min': -12,
                  'max': 12,
                  'step': 0.5,
                  'value': 0,
                  'display': '0 dB',
                  'hint': '',
                });
              }
              final values = (m['values'] as Map?) ?? const {};
              for (final c in controls.cast<Map<String, dynamic>>()) {
                final v = values[c['id']];
                if (v != null) {
                  c['value'] = v;
                  c['display'] = '$v ${c['unit']}';
                }
              }
              send(ws, page);
            case 'details':
              // The shared example, answering this request.
              final reply = jsonDecode(
                File('../protocol/examples/details_result.json')
                    .readAsStringSync(),
              ) as Map<String, dynamic>;
              reply['request_id'] = m['request_id'];
              (reply['item'] as Map<String, dynamic>)['id'] = m['item_id'];
              send(ws, reply);
            case 'browse':
              if (!paired) {
                send(ws, {
                  'type': 'error',
                  'code': 'not_paired',
                  'message': '',
                  'request_id': m['request_id'],
                });
              } else if (autoBrowse && onBrowse != null) {
                send(ws, {
                  'type': 'browse_result',
                  'request_id': m['request_id'],
                  ...onBrowse!(m),
                });
              } else if (autoBrowse) {
                send(ws, {
                  'type': 'browse_result',
                  'request_id': m['request_id'],
                  'items': [
                    {
                      'id': 'i-${m['path']}',
                      'name': 'Item',
                      'type': 'Movie',
                      'has_children': false,
                    },
                  ],
                  'rows': null,
                  'total': 1,
                });
              }
            default:
              break;
          }
        },
        onDone: () {
          if (identical(socket, ws)) socket = null;
        },
      );
    });
  }

  void send(WebSocket ws, Map<String, dynamic> m) {
    // A reply racing the test's teardown goes nowhere.
    if (ws.closeCode != null) return;
    try {
      ws.add(jsonEncode(m));
    } on StateError {
      // Closed between the check and the send.
    }
  }

  /// Sends to the current connection.
  void push(Map<String, dynamic> m) => send(socket!, m);

  /// Closes the current connection (the server keeps listening).
  Future<void> dropConnection() async {
    await socket?.close();
    socket = null;
  }

  Future<void> stop() async {
    await socket?.close();
    await _server?.close(force: true);
    _server = null;
  }

  Future<Map<String, dynamic>> next(String type) => frames
      .firstWhere((m) => m['type'] == type)
      .timeout(const Duration(seconds: 5));

  Iterable<Map<String, dynamic>> ofType(String type) =>
      received.where((m) => m['type'] == type);
}
