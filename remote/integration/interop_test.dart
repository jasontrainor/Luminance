// End-to-end check of the connection layer against the Rust mock desktop.
// Not part of the normal `flutter test` run (it needs the mock running):
//
//   cd ../desktop && cargo run -q -p remote-server --example mock_desktop -- \
//       --port 47811 --no-mdns --pairing-file /tmp/pairings.json > /tmp/mock.log &
//   LUMINANCE_PORT=47811 LUMINANCE_MOCK_LOG=/tmp/mock.log flutter test integration/interop_test.dart
@Tags(['interop'])
library;

import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:luminance_remote/connection/endpoint.dart';
import 'package:luminance_remote/connection/remote_client.dart';
import 'package:luminance_remote/connection/store.dart';
import 'package:luminance_remote/protocol/messages.dart';

Future<void> waitFor(bool Function() cond,
    {Duration timeout = const Duration(seconds: 8), required String reason}) async {
  final end = DateTime.now().add(timeout);
  while (!cond()) {
    if (DateTime.now().isAfter(end)) fail('timed out waiting for $reason');
    await Future<void>.delayed(const Duration(milliseconds: 20));
  }
}

String latestPin(String logPath) {
  final pins = RegExp(r'PAIRING PIN: (\d{4})')
      .allMatches(File(logPath).readAsStringSync())
      .map((m) => m.group(1)!)
      .toList();
  if (pins.isEmpty) fail('no PIN in $logPath');
  return pins.last;
}

void main() {
  final env = Platform.environment;
  final host = env['LUMINANCE_HOST'] ?? '127.0.0.1';
  final port = int.parse(env['LUMINANCE_PORT'] ?? '47800');
  final log = env['LUMINANCE_MOCK_LOG'];
  final ep = DesktopEndpoint(host: host, port: port, id: 'mock-desktop-0001');
  final store = MemoryStore(deviceId: 'interop-${DateTime.now().millisecondsSinceEpoch}');

  RemoteClient newClient() => RemoteClient(store: store, deviceName: 'Interop test');

  test('health endpoint', () async {
    final c = HttpClient();
    final res = await (await c.getUrl(ep.httpBase.resolve('/health'))).close();
    final body = jsonDecode(await res.transform(utf8.decoder).join()) as Map;
    expect(res.statusCode, 200);
    expect(body['ok'], true);
    expect(body['proto'], 1);
    c.close();
  });

  test('pair, control, browse, images, reconnect with token', () async {
    if (log == null) fail('set LUMINANCE_MOCK_LOG to the mock desktop output file');
    final client = newClient();
    addTearDown(client.dispose);

    // ---- pairing (one wrong PIN first)
    await client.connect(ep);
    await waitFor(() => client.pairingStep == PairingStep.enterPin, reason: 'pair_prompt');
    expect(client.desktopName, startsWith('Mock desktop'));
    await Future<void>.delayed(const Duration(milliseconds: 200)); // let the log flush
    final pin = latestPin(log);
    final wrong = ((int.parse(pin) + 1) % 10000).toString().padLeft(4, '0');
    client.confirmPin(wrong);
    await waitFor(() => client.pairingError != null, reason: 'bad_pin');
    // ignore: avoid_print
    print('bad_pin message: ${client.pairingError}');
    client.confirmPin(pin);
    await waitFor(() => client.isConnected, reason: 'paired');
    final token = await store.token(ep);
    expect(token, isNotNull);
    expect(token!.length, greaterThanOrEqualTo(32));

    // ---- state (the mock starts with an episode playing)
    await waitFor(() => client.state.value?.nowPlaying != null, reason: 'state');
    final np = client.state.value!.nowPlaying!;
    expect(np.itemId, 'ep-0-1-1');
    expect(np.audioTracks, isNotEmpty);

    // ---- commands are applied and reflected in state
    client.nav(NavAction.down);
    client.setAudioPreset(AudioPreset.night);
    await waitFor(
        () => client.state.value?.nowPlaying?.audioPreset == AudioPreset.night,
        reason: 'preset night');
    client.setAudioPreset(AudioPreset.dialogBoost);
    await waitFor(
        () => client.state.value?.nowPlaying?.audioPreset == AudioPreset.dialogBoost,
        reason: 'preset dialog_boost');
    client.setVolume(70);
    await waitFor(() => client.state.value?.nowPlaying?.volume == 70, reason: 'volume');
    client.changeVolume(5);
    await waitFor(() => client.state.value?.nowPlaying?.volume == 75, reason: 'volume +5');
    client.setMuted(true);
    await waitFor(() => client.state.value?.nowPlaying?.muted == true, reason: 'mute');
    client.setMuted(false);
    client.setSubtitleTrack(3);
    await waitFor(
        () => client.state.value?.nowPlaying?.subtitleTracks
                .any((t) => t.index == 3 && t.selected) ==
            true,
        reason: 'subtitle 3');
    client.setSubtitleTrack(null);
    await waitFor(
        () => client.state.value?.nowPlaying?.subtitleTracks.every((t) => !t.selected) == true,
        reason: 'subtitles off');
    client.setAudioTrack(2);
    await waitFor(
        () => client.state.value?.nowPlaying?.audioTracks
                .any((t) => t.index == 2 && t.selected) ==
            true,
        reason: 'audio track 2');
    client.seekAbsolute(300);
    await waitFor(() {
      final p = client.state.value?.nowPlaying?.position ?? 0;
      return p >= 300 && p < 305;
    }, reason: 'seek_absolute');
    client.seekRelative(-10);
    await waitFor(() {
      final p = client.state.value?.nowPlaying?.position ?? 0;
      return p >= 290 && p < 296;
    }, reason: 'seek_relative');
    final pausedBefore = client.state.value!.nowPlaying!.paused;
    client.playPause();
    await Future<void>.delayed(const Duration(milliseconds: 300));
    expect(client.state.value!.nowPlaying!.paused, !pausedBefore);
    client.text('beavers');

    // ---- browse
    final views = await client.browse(BrowsePath.views);
    expect(views.items!.map((i) => i.id), containsAll(['lib-movies', 'lib-shows', 'lib-kids']));
    final home = await client.browse(BrowsePath.home);
    expect(home.rows!.first.title, 'Continue Watching');
    final page1 = await client.browse(BrowsePath.items, parentId: 'lib-movies', start: 0, limit: 10);
    final page2 = await client.browse(BrowsePath.items, parentId: 'lib-movies', start: 10, limit: 10);
    expect(page1.items, hasLength(10));
    expect(page1.total, greaterThan(10));
    expect(page2.items!.first.id, isNot(page1.items!.first.id));
    final search = await client.browse(BrowsePath.items, search: 'beav');
    expect(search.items!.map((i) => i.name), contains('The Angry Beavers'));
    // Concurrent requests resolve to the right futures.
    final both = await Future.wait([
      client.browse(BrowsePath.items, parentId: 'series-0'),
      client.browse(BrowsePath.items, parentId: 'season-0-1'),
    ]);
    expect(both[0].items!.first.type, 'Season');
    expect(both[1].items!.first.type, 'Episode');
    await expectLater(client.browse(BrowsePath.items, parentId: 'nope'),
        throwsA(isA<RemoteRequestException>().having((e) => e.error.code, 'code', 'not_found')));

    // ---- play an item
    client.playItem('movie-2', resume: false);
    await waitFor(() => client.state.value?.nowPlaying?.itemId == 'movie-2', reason: 'play_item');
    expect(client.state.value!.nowPlaying!.title, 'Spirited Away');
    expect(client.state.value!.screen, Screens.player);

    // ---- images
    final url = client.imageUrl('movie-2', type: 'Primary', width: 320)!;
    final http = HttpClient();
    final res = await (await http.getUrl(Uri.parse(url))).close();
    final bytes = await res.fold<List<int>>([], (a, b) => a..addAll(b));
    expect(res.statusCode, 200);
    expect(res.headers.contentType?.mimeType, 'image/png');
    expect(bytes.take(4), [0x89, 0x50, 0x4E, 0x47]);
    final bad = await (await http.getUrl(
            Uri.parse(url.replaceFirst(RegExp(r'token=[^&]+'), 'token=wrong'))))
        .close();
    await bad.drain<void>();
    expect(bad.statusCode, anyOf(401, 403));
    http.close();

    // ---- a second client with the stored token skips pairing
    await client.disconnect(forget: false);
    final again = newClient();
    addTearDown(again.dispose);
    await again.connect(ep);
    await waitFor(() => again.isConnected, reason: 'reconnect with token');
    expect(again.pairingStep, PairingStep.none);
    await waitFor(() => again.state.value != null, reason: 'state after reconnect');
    // ignore: avoid_print
    print('interop OK: paired with "${again.desktopName}", token ${token.substring(0, 6)}…');
  });

  test('an unknown token gets welcome(paired: false)', () async {
    final s2 = MemoryStore(deviceId: 'interop-stranger');
    await s2.saveToken(ep, 'not-a-real-token-0000000000000000');
    final c = RemoteClient(store: s2, deviceName: 'Stranger');
    addTearDown(c.dispose);
    await c.connect(ep);
    await waitFor(() => c.phase == ConnectionPhase.pairing, reason: 'pairing phase');
    expect(await s2.token(ep), isNull);
    // Commands are refused before pairing: the client won't send them.
    expect(c.nav(NavAction.up), isFalse);
  });
}
