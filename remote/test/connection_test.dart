// Connection logic against an in-process fake desktop (real sockets on
// loopback). Uses plain `test`, not testWidgets, so dart:io isn't mocked.
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:luminance_remote/connection/endpoint.dart';
import 'package:luminance_remote/connection/remote_client.dart';
import 'package:luminance_remote/connection/store.dart';
import 'package:luminance_remote/protocol/messages.dart';

import 'fake_desktop.dart';

Future<void> waitFor(
  bool Function() cond, {
  Duration timeout = const Duration(seconds: 5),
  String? reason,
}) async {
  final end = DateTime.now().add(timeout);
  while (!cond()) {
    if (DateTime.now().isAfter(end)) {
      fail('timed out waiting for ${reason ?? 'condition'}');
    }
    await Future<void>.delayed(const Duration(milliseconds: 10));
  }
}

void main() {
  late FakeDesktop desktop;
  late MemoryStore store;
  late RemoteClient client;
  late DesktopEndpoint ep;

  RemoteClient makeClient({
    Duration ping = const Duration(seconds: 15),
    Duration silence = const Duration(seconds: 45),
    Duration connect = const Duration(seconds: 2),
  }) => RemoteClient(
    store: store,
    deviceName: 'Test Phone',
    pingInterval: ping,
    silenceTimeout: silence,
    backoffBase: const Duration(milliseconds: 20),
    backoffMax: const Duration(milliseconds: 100),
    connectTimeout: connect,
    requestTimeout: const Duration(seconds: 2),
  );

  setUp(() async {
    desktop = FakeDesktop();
    await desktop.start();
    store = MemoryStore(deviceId: 'dev-1');
    ep = DesktopEndpoint(host: '127.0.0.1', port: desktop.port, id: 'desk-1');
    client = makeClient();
  });

  tearDown(() async {
    client.dispose();
    await desktop.stop();
  });

  test(
    'hello -> welcome(unpaired) starts pairing; bad_pin then good PIN pairs',
    () async {
      await client.connect(ep);
      await waitFor(
        () => client.pairingStep == PairingStep.enterPin,
        reason: 'pair_prompt',
      );

      final hello = desktop.ofType('hello').single;
      expect(hello['device_id'], 'dev-1');
      expect(hello['device_name'], 'Test Phone');
      expect(hello['token'], isNull);
      expect(client.phase, ConnectionPhase.pairing);
      expect(client.desktopName, 'Test TV');
      expect(desktop.ofType('pair_request'), hasLength(1));

      // Commands are refused before pairing.
      expect(client.nav(NavAction.up), isFalse);

      client.confirmPin('0000');
      expect(client.pairingStep, PairingStep.checking);
      await waitFor(() => client.pairingError != null, reason: 'bad_pin');
      expect(client.pairingError, contains('Wrong PIN'));
      expect(client.pairingStep, PairingStep.enterPin);
      expect(client.pairingLocked, isFalse);

      client.confirmPin('1234');
      await waitFor(() => client.isConnected, reason: 'paired');
      expect(client.pairingError, isNull);
      final token = await store.token(ep);
      expect(token, startsWith('tok1-'));
      expect(client.token, token);
      // Token is findable by address too (manual entry later).
      expect(
        await store.token(
          DesktopEndpoint(host: '127.0.0.1', port: desktop.port),
        ),
        token,
      );

      await waitFor(() => client.state.value != null, reason: 'state');
      expect(client.state.value!.screen, 'home');
      expect(store.last, ep);
    },
  );

  test('too many wrong PINs gives pairing_locked', () async {
    await desktop.stop();
    desktop = FakeDesktop(maxTries: 2);
    await desktop.start();
    ep = DesktopEndpoint(host: '127.0.0.1', port: desktop.port);
    await client.connect(ep);
    await waitFor(() => client.pairingStep == PairingStep.enterPin);
    client.confirmPin('1111');
    await waitFor(() => client.pairingError != null);
    client.confirmPin('2222');
    await waitFor(() => client.pairingLocked, reason: 'pairing_locked');
    expect(client.pairingStep, PairingStep.enterPin);
    expect(client.pairingError, contains('Too many'));
  });

  test(
    'stored token: hello carries it and welcome(paired) connects directly',
    () async {
      desktop.tokens.add('secret-token');
      await store.saveToken(ep, 'secret-token');
      await client.connect(ep);
      await waitFor(() => client.isConnected);
      expect(desktop.ofType('hello').single['token'], 'secret-token');
      expect(desktop.ofType('pair_request'), isEmpty);
    },
  );

  test('revoked token is cleared and pairing starts', () async {
    await store.saveToken(ep, 'old-token');
    await client.connect(ep);
    await waitFor(() => client.pairingStep == PairingStep.enterPin);
    expect(await store.token(ep), isNull);
  });

  test('reconnects with the token after the connection drops', () async {
    desktop.tokens.add('t1');
    await store.saveToken(ep, 't1');
    await client.connect(ep);
    await waitFor(() => client.isConnected);
    expect(desktop.connections, 1);

    final phases = <ConnectionPhase>[];
    client.addListener(() => phases.add(client.phase));
    await desktop.dropConnection();
    await waitFor(
      () => desktop.connections == 2 && client.isConnected,
      reason: 'reconnect',
    );
    expect(phases, contains(ConnectionPhase.reconnecting));
    final hellos = desktop.ofType('hello').toList();
    expect(hellos, hasLength(2));
    expect(hellos.last['token'], 't1');
    expect(client.reconnectAttempt, 0);
  });

  test('keeps retrying while the desktop is down, then connects', () async {
    desktop.tokens.add('t1');
    await store.saveToken(ep, 't1');
    final port = desktop.port;
    await desktop.stop();
    await client.connect(ep);
    await waitFor(
      () => client.reconnectAttempt >= 3,
      reason: 'several failures',
    );
    expect(client.phase, ConnectionPhase.reconnecting);
    expect(client.lastError, isNotNull);

    desktop = FakeDesktop()..tokens.add('t1');
    await desktop.start(port: port);
    await waitFor(() => client.isConnected, reason: 'connect after restart');
  });

  test('state updates replace the previous state', () async {
    desktop.tokens.add('t');
    await store.saveToken(ep, 't');
    await client.connect(ep);
    await waitFor(() => client.state.value != null);
    expect(client.state.value!.nowPlaying, isNull);

    desktop.push({
      'type': 'state',
      'screen': 'player',
      'now_playing': {
        'item_id': 'a1',
        'title': 'Born to Be Beavers',
        'subtitle': null,
        'position': 12.5,
        'duration': 661.0,
        'paused': false,
        'volume': 50,
        'muted': false,
        'audio_preset': 'normalize',
        'audio_tracks': [
          {'index': 1, 'label': 'English', 'selected': true},
        ],
        'subtitle_tracks': [],
      },
    });
    await waitFor(() => client.state.value?.nowPlaying != null);
    final np = client.state.value!.nowPlaying!;
    expect(client.state.value!.screen, 'player');
    expect(np.audioPreset, AudioPreset.normalize);
    expect(np.volume, 50);

    // Relative volume uses the last known level and adds up across quick presses.
    client.changeVolume(5);
    client.changeVolume(5);
    await waitFor(() => desktop.ofType('set_volume').length == 2);
    expect(desktop.ofType('set_volume').map((m) => m['level']), [55, 60]);

    client.setAudioPreset(AudioPreset.night);
    final preset = await desktop.next('set_audio_preset');
    expect(preset['preset'], 'night');
    // Optimistic update shows the new preset right away.
    expect(client.state.value!.nowPlaying!.audioPreset, AudioPreset.night);

    client.seekAbsolute(100);
    final seek = await desktop.next('playback');
    expect(seek, {
      'type': 'playback',
      'action': 'seek_absolute',
      'value': 100.0,
    });

    desktop.push({'type': 'state', 'screen': 'home', 'now_playing': null});
    await waitFor(() => client.state.value?.nowPlaying == null);
  });

  test('browse results are matched to requests by request_id', () async {
    desktop.tokens.add('t');
    desktop.autoBrowse = false;
    await store.saveToken(ep, 't');
    await client.connect(ep);
    await waitFor(() => client.isConnected);

    final fHome = client.browse(BrowsePath.home);
    final fItems = client.browse(
      BrowsePath.items,
      parentId: 'lib1',
      start: 0,
      limit: 50,
    );
    final fBad = client.browse(BrowsePath.items, parentId: 'missing');
    final badCheck = expectLater(
      fBad,
      throwsA(
        isA<RemoteRequestException>().having(
          (e) => e.error.code,
          'code',
          'not_found',
        ),
      ),
    );
    await waitFor(() => desktop.ofType('browse').length == 3);
    final reqs = desktop.ofType('browse').toList();
    final ids = reqs.map((r) => r['request_id']).toSet();
    expect(ids, hasLength(3), reason: 'request ids are unique');
    expect(reqs[1]['parent_id'], 'lib1');
    expect(reqs[1]['limit'], 50);

    // Answer out of order.
    desktop.push({
      'type': 'error',
      'code': 'not_found',
      'message': 'No such item',
      'request_id': reqs[2]['request_id'],
    });
    desktop.push({
      'type': 'browse_result',
      'request_id': reqs[1]['request_id'],
      'items': [
        {
          'id': 'e1',
          'name': 'Ep 1',
          'type': 'Episode',
          'has_children': false,
          'progress': 0.5,
        },
      ],
      'total': 1,
    });
    desktop.push({
      'type': 'browse_result',
      'request_id': reqs[0]['request_id'],
      'rows': [
        {'title': 'Continue Watching', 'items': []},
      ],
    });

    final home = await fHome;
    final items = await fItems;
    expect(home.rows!.single.title, 'Continue Watching');
    expect(home.items, isNull);
    expect(items.items!.single.id, 'e1');
    expect(items.items!.single.isResumable, isTrue);
    expect(items.total, 1);
    await badCheck;
  });

  test('pending browse fails when the connection drops', () async {
    desktop.tokens.add('t');
    desktop.autoBrowse = false;
    await store.saveToken(ep, 't');
    await client.connect(ep);
    await waitFor(() => client.isConnected);
    final f = client.browse(BrowsePath.views);
    final expectation = expectLater(f, throwsA(isA<NotConnectedException>()));
    await desktop.next('browse');
    await desktop.dropConnection();
    await expectation;
  });

  test('browse before connecting fails fast', () async {
    await expectLater(
      client.browse(BrowsePath.home),
      throwsA(isA<NotConnectedException>()),
    );
  });

  test('pings on the interval; reconnects after silence', () async {
    client.dispose();
    client = makeClient(
      ping: const Duration(milliseconds: 60),
      silence: const Duration(milliseconds: 400),
      connect: const Duration(milliseconds: 500),
    );
    desktop.tokens.add('t');
    await store.saveToken(ep, 't');
    await client.connect(ep);
    await waitFor(() => client.isConnected, reason: 'first connect');
    await waitFor(() => desktop.ofType('ping').length >= 2, reason: 'pings');
    expect(desktop.connections, 1);

    // The desktop goes quiet (no pongs): the remote gives up and reconnects.
    desktop.silent = true;
    await waitFor(
      () => desktop.connections >= 2,
      timeout: const Duration(seconds: 3),
      reason: 'reconnect after silence',
    );
    desktop.silent = false;
    // The hello on the second socket went unanswered; the handshake timeout
    // drops it and the next attempt succeeds.
    await waitFor(() => client.isConnected, reason: 'connected again');
  });

  test('pause closes the socket; resume reconnects right away', () async {
    desktop.tokens.add('t');
    await store.saveToken(ep, 't');
    await client.connect(ep);
    await waitFor(() => client.isConnected);
    client.pause();
    expect(client.phase, ConnectionPhase.paused);
    await waitFor(() => desktop.socket == null, reason: 'socket closed');
    client.resume();
    await waitFor(() => client.isConnected && desktop.connections == 2);
  });

  test('disconnect forgets the last desktop and stops retrying', () async {
    desktop.tokens.add('t');
    await store.saveToken(ep, 't');
    await client.connect(ep);
    await waitFor(() => client.isConnected);
    await client.disconnect();
    expect(client.phase, ConnectionPhase.idle);
    expect(client.endpoint, isNull);
    expect(store.last, isNull);
    await Future<void>.delayed(const Duration(milliseconds: 300));
    expect(desktop.connections, 1);
  });

  test('not_paired while connected restarts pairing', () async {
    desktop.tokens.add('t');
    await store.saveToken(ep, 't');
    await client.connect(ep);
    await waitFor(() => client.isConnected);
    desktop.push({
      'type': 'error',
      'code': 'not_paired',
      'message': 'Revoked',
      'request_id': null,
    });
    await waitFor(() => client.pairingStep == PairingStep.enterPin);
    expect(await store.token(ep), isNull);
  });

  test('other errors are surfaced on the errors stream', () async {
    desktop.tokens.add('t');
    await store.saveToken(ep, 't');
    await client.connect(ep);
    await waitFor(() => client.isConnected);
    final f = client.errors.first.timeout(const Duration(seconds: 2));
    desktop.push({
      'type': 'error',
      'code': 'unavailable',
      'message': 'Not logged in',
      'request_id': null,
    });
    final e = await f;
    expect(e.code, ErrorCodes.unavailable);
  });

  test('image URLs carry the token; cache keys do not', () async {
    desktop.tokens.add('tok');
    await store.saveToken(ep, 'tok');
    await client.connect(ep);
    await waitFor(() => client.isConnected);
    final url = Uri.parse(
      client.imageUrl('abc', type: 'Backdrop', width: 480)!,
    );
    expect(url.path, '/image/abc');
    expect(url.queryParameters, {
      'type': 'Backdrop',
      'w': '480',
      'token': 'tok',
    });
    expect(
      client.imageCacheKey('abc', type: 'Backdrop', width: 480),
      isNot(contains('tok')),
    );
  });

  test(
    'rediscovered address (same desktop id) is used while reconnecting',
    () async {
      desktop.tokens.add('t');
      await store.saveToken(
        const DesktopEndpoint(host: 'x', id: 'desk-1'),
        't',
      );
      // Remembered address is dead (port 1); discovery then finds it elsewhere.
      await client.connect(
        const DesktopEndpoint(
          host: '127.0.0.1',
          port: 1,
          id: 'desk-1',
          name: 'TV',
        ),
      );
      await waitFor(() => client.phase == ConnectionPhase.reconnecting);
      client.updateAddress(
        DesktopEndpoint(host: '127.0.0.1', port: desktop.port, id: 'other'),
      );
      await Future<void>.delayed(const Duration(milliseconds: 100));
      expect(
        client.isConnected,
        isFalse,
        reason: 'a different desktop id is ignored',
      );
      client.updateAddress(
        DesktopEndpoint(host: '127.0.0.1', port: desktop.port, id: 'desk-1'),
      );
      await waitFor(
        () => client.isConnected,
        reason: 'connected at new address',
      );
      expect(client.endpoint!.port, desktop.port);
      expect(store.last!.port, desktop.port);
      expect(desktop.ofType('hello').single['token'], 't');
    },
  );

  test('connect timeout to an unreachable host goes to reconnecting', () async {
    // Nothing listens here (port 1 on loopback is refused immediately).
    await client.connect(const DesktopEndpoint(host: '127.0.0.1', port: 1));
    await waitFor(() => client.phase == ConnectionPhase.reconnecting);
    expect(client.lastError, isNotNull);
    unawaited(client.disconnect());
  });
}
