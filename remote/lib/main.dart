import 'dart:async';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'branding.dart';
import 'connection/discovery.dart';
import 'connection/endpoint.dart';
import 'connection/remote_client.dart';
import 'connection/store.dart';
import 'platform.dart';
import 'ui/app_scope.dart';
import 'ui/connect_screen.dart';
import 'ui/shell.dart';
import 'ui/theme.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  SystemChrome.setEnabledSystemUIMode(SystemUiMode.edgeToEdge);
  SystemChrome.setSystemUIOverlayStyle(
    const SystemUiOverlayStyle(
      statusBarColor: Colors.transparent,
      systemNavigationBarColor: Colors.transparent,
      systemNavigationBarIconBrightness: Brightness.light,
    ),
  );

  final store = PrefsStore.create();
  final results = await Future.wait([
    PlatformBridge.instance.deviceName(),
    store.lastDesktop(),
  ]);
  final deviceName = results[0] as String;
  final last = results[1] as DesktopEndpoint?;
  final settings = AppSettings(store);
  await settings.load();

  final services = AppServices(
    client: RemoteClient(store: store, deviceName: deviceName),
    discovery: DesktopDiscovery(),
    store: store,
    settings: settings,
  );
  // Updates from GitHub releases: version now, the check in the background.
  await services.updater.init();
  unawaited(services.updater.checkIfDue());
  // Reconnect to the last desktop straight away.
  if (last != null) services.client.connect(last);

  runApp(AppScope(services: services, child: const JfRemoteApp()));
}

class JfRemoteApp extends StatefulWidget {
  const JfRemoteApp({super.key});

  @override
  State<JfRemoteApp> createState() => _JfRemoteAppState();
}

class _JfRemoteAppState extends State<JfRemoteApp> with WidgetsBindingObserver {
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState s) {
    final client = context.client;
    switch (s) {
      case AppLifecycleState.resumed:
        client.resume();
      case AppLifecycleState.paused:
        client.pause();
      default:
        break;
    }
  }

  @override
  Widget build(BuildContext context) {
    final client = context.client;
    return MaterialApp(
      title: kAppName,
      debugShowCheckedModeBanner: false,
      theme: buildTheme(),
      darkTheme: buildTheme(),
      themeMode: ThemeMode.dark,
      home: ListenableBuilder(
        listenable: client,
        builder: (context, _) => AnimatedSwitcher(
          duration: const Duration(milliseconds: 250),
          child: client.endpoint == null
              ? const ConnectScreen(key: ValueKey('connect'))
              : Shell(key: ValueKey(client.endpoint!.address)),
        ),
      ),
    );
  }
}
