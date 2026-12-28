// UI smoke test: drives the real app (connect -> pair -> remote -> browse ->
// now playing) against the fake desktop at a phone-sized viewport, failing on
// any layout overflow or exception. Set SCREENSHOT_DIR to also save PNGs.
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:luminance_remote/connection/discovery.dart';
import 'package:luminance_remote/connection/endpoint.dart';
import 'package:luminance_remote/connection/remote_client.dart';
import 'package:luminance_remote/connection/store.dart';
import 'package:luminance_remote/main.dart';
import 'package:luminance_remote/ui/alphabet_scroller.dart';
import 'package:luminance_remote/ui/app_scope.dart';
import 'package:luminance_remote/ui/widgets.dart';
import 'package:material_ui/material_ui.dart';

import 'fake_desktop.dart';

Future<void> loadFonts() async {
  final dir =
      '${Platform.environment['FLUTTER_ROOT'] ?? '${Platform.environment['HOME']}/Android/flutter'}'
      '/bin/cache/artifacts/material_fonts';
  Future<void> load(String family, List<String> files) async {
    final loader = FontLoader(family);
    for (final f in files) {
      final file = File('$dir/$f');
      if (!file.existsSync()) return;
      loader.addFont(
        Future.value(ByteData.sublistView(file.readAsBytesSync())),
      );
    }
    await loader.load();
  }

  await load('Roboto', [
    'Roboto-Regular.ttf',
    'Roboto-Medium.ttf',
    'Roboto-Bold.ttf',
    'Roboto-Black.ttf',
  ]);
  await load('MaterialIcons', ['MaterialIcons-Regular.otf']);
}

Map<String, dynamic> item(
  String id,
  String name,
  String type, {
  bool children = false,
  String? subtitle,
  int? year,
  double? progress,
  bool? played,
}) => {
  'id': id,
  'name': name,
  'type': type,
  'subtitle': subtitle,
  'year': year,
  'runtime_seconds': 661.0,
  'played': played,
  'progress': progress,
  'has_children': children,
};

Map<String, dynamic> browse(Map<String, dynamic> req) {
  switch (req['path']) {
    case 'views':
      return {
        'items': [
          item('lib-movies', 'Movies', 'CollectionFolder', children: true),
          item('lib-shows', 'Shows', 'CollectionFolder', children: true),
          item('lib-kids', 'Kids', 'CollectionFolder', children: true),
        ],
        'total': 3,
      };
    case 'home':
      return {
        'rows': [
          {
            'title': 'Continue Watching',
            'items': [
              item(
                'e1',
                'Born to Be Beavers',
                'Episode',
                subtitle: 'The Angry Beavers · S1E1',
                progress: 0.25,
              ),
              item('m4', 'Arrival', 'Movie', year: 2016, progress: 0.4),
            ],
          },
          {
            'title': 'Latest Movies',
            'items': [
              for (var i = 0; i < 8; i++)
                item(
                  'm$i',
                  'Movie number $i with a long title',
                  'Movie',
                  year: 1990 + i,
                  played: i == 1,
                ),
            ],
          },
        ],
      };
    default:
      if (req['parent_id'] == 'lib-shows') {
        // 78 shows, three under each letter, paged, with the letter index.
        final all = [
          for (final l in 'ABCDEFGHIJKLMNOPQRSTUVWXYZ'.split(''))
            for (var i = 1; i <= 3; i++) '$l show $i',
        ];
        final start = (req['start'] as int?) ?? 0;
        final limit = (req['limit'] as int?) ?? 100;
        return {
          'items': [
            for (final (i, n) in all.skip(start).take(limit).indexed)
              item('s${start + i}', n, 'Series', children: true, year: 2000),
          ],
          'total': all.length,
          if (req['letters'] == true)
            'letters': {
              for (var i = 0; i < 26; i++) String.fromCharCode(65 + i): i * 3,
            },
        };
      }
      return {
        'items': [
          for (var i = 0; i < 12; i++)
            item('c$i', 'Child $i', 'Movie', year: 2000 + i),
        ],
        'total': 12,
      };
  }
}

void main() {
  final shotDir = Platform.environment['SCREENSHOT_DIR'];
  final boundaryKey = GlobalKey();

  testWidgets('connect, pair, remote, browse, now playing', (tester) async {
    await loadFonts();
    ArtImage.loadImages = false;
    tester.view.physicalSize = const Size(1440, 3120);
    tester.view.devicePixelRatio = 3.5;
    addTearDown(tester.view.reset);

    Future<void> shot(String name) async {
      await tester.pump(const Duration(milliseconds: 400));
      if (shotDir == null) return;
      final boundary = tester.renderObject<RenderRepaintBoundary>(
        find.byKey(boundaryKey),
      );
      final bytes = await tester.runAsync(() async {
        final img = await boundary.toImage(pixelRatio: 1.5);
        return img.toByteData(format: ui.ImageByteFormat.png);
      });
      File('$shotDir/$name.png').writeAsBytesSync(bytes!.buffer.asUint8List());
    }

    Future<void> settle([int ms = 150]) async {
      await tester.pump(const Duration(milliseconds: 50));
      await tester.runAsync(
        () => Future<void>.delayed(Duration(milliseconds: ms)),
      );
      await tester.pump(const Duration(milliseconds: 300));
      await tester.runAsync(
        () => Future<void>.delayed(Duration(milliseconds: ms)),
      );
      await tester.pump(const Duration(milliseconds: 300));
      await tester.pump(const Duration(milliseconds: 300));
    }

    final desktop = FakeDesktop(name: 'Living room PC')..onBrowse = browse;
    desktop.stateMsg = {
      'type': 'state',
      'screen': 'player',
      'now_playing': {
        'item_id': 'e1',
        'title': 'Born to Be Beavers',
        'subtitle': 'The Angry Beavers · S1E1',
        'position': 165.0,
        'duration': 661.0,
        'paused': true,
        'volume': 80,
        'muted': false,
        'audio_preset': 'normalize',
        'audio_tracks': [
          {'index': 1, 'label': 'English · Stereo', 'selected': true},
          {'index': 2, 'label': 'Español · Stereo', 'selected': false},
        ],
        'subtitle_tracks': [
          {'index': 3, 'label': 'English', 'selected': false},
        ],
      },
    };
    await tester.runAsync(desktop.start);

    final store = MemoryStore(deviceId: 'ui');
    final settings = AppSettings(store);
    final services = AppServices(
      client: RemoteClient(store: store, deviceName: 'Test phone'),
      discovery: DesktopDiscovery(),
      store: store,
      settings: settings,
    );

    await tester.pumpWidget(
      RepaintBoundary(
        key: boundaryKey,
        child: AppScope(services: services, child: const JfRemoteApp()),
      ),
    );
    await settle();
    expect(find.text('Choose the TV to control'), findsOneWidget);
    await shot('1_connect');

    await tester.runAsync(
      () => services.client.connect(
        DesktopEndpoint(host: '127.0.0.1', port: desktop.port, id: 'd1'),
      ),
    );
    await settle(300);
    expect(services.client.pairingStep, PairingStep.enterPin);
    expect(find.text('Pair with Living room PC'), findsOneWidget);
    await shot('2_pair');

    // Wrong PIN first.
    for (final d in ['9', '9', '9', '9']) {
      await tester.tap(find.text(d).last);
      await tester.pump(const Duration(milliseconds: 50));
    }
    await tester.pump(const Duration(milliseconds: 200));
    await settle(300);
    expect(services.client.pairingError, isNotNull);
    await shot('3_bad_pin');

    for (final d in ['1', '2', '3', '4']) {
      await tester.tap(find.text(d).last);
      await tester.pump(const Duration(milliseconds: 50));
    }
    await tester.pump(const Duration(milliseconds: 200));
    await settle(300);
    expect(services.client.isConnected, isTrue);
    expect(find.text('OK'), findsOneWidget);
    await shot('4_remote');

    // D-pad press sends nav.
    await tester.tap(find.text('OK'));
    await settle();
    expect(desktop.ofType('nav').last['action'], 'select');

    // A text field opens on the TV: the phone's keyboard opens by itself,
    // typing goes across as you type, and it closes when the TV's does.
    desktop.push({
      ...desktop.stateMsg,
      'text_field': {'label': 'Search', 'text': 'be', 'secret': false},
    });
    await settle();
    expect(
      find.text('Shows on the TV as you type. Enter accepts it.'),
      findsOneWidget,
    );
    await shot('4b_keyboard');
    await tester.enterText(find.byType(TextField), 'beavers');
    await settle(300);
    expect(desktop.ofType('text').last['text'], 'beavers');
    expect(desktop.ofType('text').last['submit'], false);
    desktop.push({...desktop.stateMsg, 'text_field': null});
    await settle();
    expect(
      find.text('Shows on the TV as you type. Enter accepts it.'),
      findsNothing,
    );

    settings.setTouchpad(true);
    await settle();
    await shot('5_touchpad');
    settings.setTouchpad(false);
    await settle();

    await tester.tap(find.text('Browse'));
    await settle(300);
    expect(find.text('Continue Watching'), findsOneWidget);
    await shot('6_browse');

    await tester.tap(find.text('Movies').last);
    await settle(300);
    expect(find.text('12 titles'), findsOneWidget);
    await shot('7_library');

    await tester.tap(find.text('Child 0').last);
    await settle();
    // The film's page: the shared details example (an episode, partly watched).
    expect(find.text('Resume from 2:45'), findsOneWidget);
    expect(find.text('The Angry Beavers'), findsOneWidget);
    await shot('8_item');
    await tester.tap(find.text('Resume from 2:45'));
    await settle();
    expect(desktop.ofType('play_item').last['item_id'], 'c0');
    expect(desktop.ofType('play_item').last['resume'], isTrue);
    await tester.tap(find.text('Watched'));
    await settle();
    expect(desktop.ofType('details').last['played'], isTrue);
    await tester.drag(find.text('Resume from 2:45'), const Offset(0, -600));
    await settle();
    await shot('8b_item_episodes');
    await tester.tap(find.byTooltip('Back').last);
    await settle();
    await tester.tap(find.byTooltip('Back').last);
    await settle();
    expect(find.text('Continue Watching'), findsOneWidget);

    // A long library sorted by name gets the A–Z scroller: holding M jumps there.
    await tester.tap(find.text('Shows').last);
    await settle(300);
    expect(desktop.ofType('browse').last['letters'], isTrue);
    expect(find.text('A show 1').last, findsOneWidget);
    final size = tester.getSize(find.byType(GridView));
    final topLeft = tester.getTopLeft(find.byType(GridView));
    final m = (alphabet.indexOf('M') + 0.5) / alphabet.length;
    final hold = await tester.startGesture(
      topLeft + Offset(size.width - 8, size.height * m),
    );
    await settle(300);
    await shot('7b_alphabet');
    await hold.up();
    await settle(300);
    expect(find.text('A show 1'), findsNothing);
    expect(find.text('M show 1').last, findsOneWidget);
    await tester.tap(find.byTooltip('Back').last);
    await settle();

    // Expand Now Playing from the mini bar.
    await tester.tap(find.text('Born to Be Beavers').last);
    await settle();
    expect(find.text('NOW PLAYING'), findsOneWidget);
    await shot('9_now_playing');
    await tester.tap(find.text('Night'));
    await settle();
    expect(desktop.ofType('set_audio_preset').last['preset'], 'night');
    await shot('10_now_playing_night');

    await tester.drag(find.text('NOW PLAYING'), const Offset(0, -900));
    await settle();
    await shot('11_now_playing_tracks');
    await tester.tap(find.text('Subtitles'));
    await settle();
    await shot('12_subtitle_picker');
    await tester.tap(find.text('English').last);
    await settle();
    expect(desktop.ofType('set_subtitle_track').last['index'], 3);

    // About this episode: cast and links, asked of the desktop.
    final opened = <String>[];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      const MethodChannel('luminance/platform'),
      (call) async {
        if (call.method == 'openUrl') opened.add(call.arguments as String);
        return call.method == 'openUrl' ? true : null;
      },
    );
    await tester.drag(find.text('TRACKS'), const Offset(0, -900));
    await settle();
    expect(desktop.ofType('details').last['item_id'], isNotEmpty);
    expect(find.text('ABOUT THIS EPISODE'), findsOneWidget);
    expect(find.text('IN THIS EPISODE'), findsOneWidget);
    expect(find.text('Richard Steven Horvitz'), findsOneWidget);
    expect(find.text('SHOW CAST'), findsOneWidget);
    expect(find.text('Directed by Mitch Schauer'), findsOneWidget);
    await shot('13_details');
    await tester.tap(find.text('IMDb'));
    await settle();
    expect(opened, ['https://www.imdb.com/title/tt0627531']);

    // Player settings: the desktop's player options, changed from the phone.
    await tester.scrollUntilVisible(
      find.text('Player settings'),
      -200,
      scrollable: find.byType(Scrollable).last,
    );
    await tester.tap(find.text('Player settings'));
    await settle(300);
    expect(desktop.ofType('settings').last['page'], 'player');
    expect(find.text('Subtitle timing'), findsOneWidget);
    await shot('14_player_settings');
    await tester.tap(find.byTooltip('More').first);
    await settle(300);
    final step = desktop.ofType('settings_change').last;
    expect(
      [step['page'], step['id'], step['value']],
      ['player', 'speed', '+1'],
    );
    await tester.tap(find.text('Quality'));
    await settle(300);
    await tester.tap(find.text('120 Mbps'));
    await settle(300);
    final pick = desktop.ofType('settings_change').last;
    expect([pick['id'], pick['value']], ['quality', '1']);
    await tester.tap(find.byType(BackButton));
    await settle(300);

    // Custom sound: the TV's chain, set precisely from the phone.
    await tester.scrollUntilVisible(
      find.text('Adjust'),
      -200,
      scrollable: find
          .ancestor(of: find.text('TRACKS'), matching: find.byType(Scrollable))
          .first,
    );
    await tester.tap(find.text('Adjust'));
    await settle(300);
    expect(desktop.ofType('sound'), isNotEmpty);
    expect(find.text('Custom sound'), findsOneWidget);
    expect(find.text('You hear'), findsOneWidget);
    expect(find.text('COMPRESSOR'), findsOneWidget);
    await shot('15_sound');
    await tester.tap(find.byTooltip('More').first);
    await settle(300);
    final set = desktop.ofType('set_sound').last;
    expect(set['values'], {'threshold-db': -29.0});

    // A/B: the original plays while the button is held.
    final ab = await tester.startGesture(
      tester.getCenter(find.text('Hold to hear the original (A/B)')),
    );
    await settle(200);
    expect(desktop.ofType('set_sound').last['bypass'], true);
    await ab.up();
    await settle(200);
    expect(desktop.ofType('set_sound').last['bypass'], false);

    // Profiles: save these settings under a new name.
    expect(find.text('Headphones'), findsOneWidget);
    expect(find.textContaining('Use on Built-in audio'), findsOneWidget);
    await tester.tap(find.byTooltip('Profile actions'));
    await settle(200);
    await tester.tap(find.text('Save as new profile…'));
    await settle(200);
    await tester.enterText(find.byType(TextField), 'Late night');
    await tester.tap(find.text('Save'));
    await settle(300);
    final made = desktop.ofType('set_sound').last;
    expect([made['action'], made['name']], ['new', 'Late night']);
    await tester.drag(find.text('COMPRESSOR'), const Offset(0, -700));
    await settle(300);
    expect(find.text('EQUALIZER'), findsOneWidget);
    await shot('16_sound_eq');
    await tester.tap(find.byType(BackButton));
    await settle(300);

    // Tear down: leave the app, stop timers and sockets.
    await tester.pumpWidget(const SizedBox());
    await tester.runAsync(() async {
      services.client.dispose();
      await desktop.stop();
    });
  });
}
