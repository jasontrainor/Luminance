import '../update/update_banner.dart';

import 'dart:async';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../connection/discovery.dart';
import '../connection/remote_client.dart';
import '../platform.dart';
import 'app_scope.dart';
import 'browse_view.dart';
import 'keyboard_sheet.dart';
import 'now_playing.dart';
import 'profile_picture.dart';
import 'pairing_view.dart';
import 'remote_view.dart';
import 'theme.dart';
import 'tv_settings.dart';
import 'widgets.dart';

/// Main screen once a desktop is chosen: header, Remote/Browse tabs,
/// Now Playing bar, plus the pairing and connecting states.
class Shell extends StatefulWidget {
  const Shell({super.key});

  @override
  State<Shell> createState() => _ShellState();
}

class _ShellState extends State<Shell> {
  int _tab = 0;
  final _browseNav = GlobalKey<NavigatorState>();
  StreamSubscription<int>? _volSub;
  bool _discovering = false;
  late final RemoteClient _client = context.client;
  late final AppSettings _settings = context.services.settings;
  late final DesktopDiscovery _discovery = context.services.discovery;

  @override
  void initState() {
    super.initState();
    _client.addListener(_syncVolumeKeys);
    _client.addListener(_syncDiscovery);
    _settings.addListener(_syncVolumeKeys);
    _volSub = PlatformBridge.instance.volumeKeys.listen((d) {
      HapticFeedback.selectionClick();
      _client.changeVolume(d * 5);
    });
    _syncVolumeKeys();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _syncDiscovery();
    });
  }

  /// While the desktop can't be reached, look for it on the network in case
  /// its address changed (matched by desktop id).
  void _syncDiscovery() {
    final d = _discovery;
    final lost =
        (_client.phase == ConnectionPhase.reconnecting ||
            _client.phase == ConnectionPhase.connecting) &&
        (_client.endpoint?.id?.isNotEmpty ?? false);
    if (lost && !_discovering) {
      _discovering = true;
      d.addListener(_onDiscovered);
      d.start();
    } else if (!lost && _discovering) {
      _discovering = false;
      d.removeListener(_onDiscovered);
      d.stop();
    }
  }

  void _onDiscovered() {
    for (final found in _discovery.desktops) {
      _client.updateAddress(found);
    }
  }

  void _syncVolumeKeys() {
    PlatformBridge.instance.setInterceptVolumeKeys(
      _settings.volumeKeys && _client.isConnected,
    );
  }

  @override
  void dispose() {
    _client.removeListener(_syncVolumeKeys);
    _client.removeListener(_syncDiscovery);
    _settings.removeListener(_syncVolumeKeys);
    if (_discovering) {
      _discovery.removeListener(_onDiscovered);
      _discovery.stop();
    }
    _volSub?.cancel();
    PlatformBridge.instance.setInterceptVolumeKeys(false);
    super.dispose();
  }

  void _onPop() {
    if (_tab == 1 && (_browseNav.currentState?.canPop() ?? false)) {
      _browseNav.currentState!.pop();
    } else if (_tab != 0) {
      setState(() => _tab = 0);
    } else {
      SystemNavigator.pop();
    }
  }

  @override
  Widget build(BuildContext context) {
    final client = _client;
    return PopScope(
      canPop: false,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop) _onPop();
      },
      child: ErrorListener(
        child: TypingWatcher(
          client: client,
          child: Scaffold(
            body: SafeArea(
              bottom: false,
              child: ListenableBuilder(
                listenable: client,
                builder: (context, _) {
                  final Widget body;
                  if (client.phase == ConnectionPhase.pairing) {
                    body = const PairingView(key: ValueKey('pair'));
                  } else if (client.phase == ConnectionPhase.connecting ||
                      (client.phase == ConnectionPhase.reconnecting &&
                          client.token == null &&
                          client.state.value == null)) {
                    body = _Connecting(
                      key: const ValueKey('connecting'),
                      client: client,
                    );
                  } else {
                    body = KeyedSubtree(
                      key: const ValueKey('main'),
                      child: Column(
                        children: [
                          const UpdateBanner(),
                          _ReconnectBanner(client: client),
                          Expanded(
                            child: IndexedStack(
                              index: _tab,
                              children: [
                                const RemoteView(),
                                Navigator(
                                  key: _browseNav,
                                  onGenerateRoute: (_) => MaterialPageRoute(
                                    builder: (_) => const BrowseHome(),
                                  ),
                                ),
                              ],
                            ),
                          ),
                          const NowPlayingBar(),
                        ],
                      ),
                    );
                  }
                  return Column(
                    children: [
                      _Header(client: client),
                      Expanded(
                        child: AnimatedSwitcher(
                          duration: const Duration(milliseconds: 220),
                          child: body,
                        ),
                      ),
                    ],
                  );
                },
              ),
            ),
            bottomNavigationBar: ListenableBuilder(
              listenable: client,
              builder: (context, _) {
                if (client.phase == ConnectionPhase.pairing ||
                    client.phase == ConnectionPhase.connecting) {
                  return const SizedBox.shrink();
                }
                return NavigationBar(
                  selectedIndex: _tab,
                  onDestinationSelected: (i) {
                    HapticFeedback.selectionClick();
                    if (i == _tab && i == 1) {
                      _browseNav.currentState?.popUntil((r) => r.isFirst);
                    }
                    setState(() => _tab = i);
                  },
                  destinations: const [
                    NavigationDestination(
                      icon: Icon(Icons.gamepad_outlined),
                      selectedIcon: Icon(Icons.gamepad_rounded),
                      label: 'Remote',
                    ),
                    NavigationDestination(
                      icon: Icon(Icons.video_library_outlined),
                      selectedIcon: Icon(Icons.video_library_rounded),
                      label: 'Browse',
                    ),
                  ],
                );
              },
            ),
          ),
        ),
      ),
    );
  }
}

class _Header extends StatelessWidget {
  const _Header({required this.client});
  final RemoteClient client;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.fromLTRB(20, 10, 8, 6),
      child: Row(
        children: [
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  client.desktopName,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(
                    fontSize: 22,
                    fontWeight: FontWeight.w800,
                  ),
                ),
                const SizedBox(height: 2),
                ConnectionPill(client: client),
              ],
            ),
          ),
          IconButton(
            tooltip: 'Settings',
            icon: const Icon(Icons.tune_rounded),
            onPressed: () => showModalBottomSheet<void>(
              context: context,
              // Taller than the default cap (9/16 of the screen) when it needs to be, and
              // scrollable, so the last rows clear the navigation bar on small screens.
              isScrollControlled: true,
              useSafeArea: true,
              builder: (_) => const _SettingsSheet(),
            ),
          ),
        ],
      ),
    );
  }
}

class _ReconnectBanner extends StatelessWidget {
  const _ReconnectBanner({required this.client});
  final RemoteClient client;

  @override
  Widget build(BuildContext context) {
    final show =
        client.phase == ConnectionPhase.reconnecting ||
        client.phase == ConnectionPhase.paused;
    return AnimatedSize(
      duration: const Duration(milliseconds: 200),
      curve: Curves.easeOut,
      child: !show
          ? const SizedBox(width: double.infinity)
          : Container(
              width: double.infinity,
              margin: const EdgeInsets.fromLTRB(16, 4, 16, 6),
              padding: const EdgeInsets.fromLTRB(16, 10, 8, 10),
              decoration: BoxDecoration(
                color: Palette.warn.withValues(alpha: 0.12),
                borderRadius: BorderRadius.circular(16),
                border: Border.all(color: Palette.warn.withValues(alpha: 0.35)),
              ),
              child: Row(
                children: [
                  const Icon(
                    Icons.wifi_off_rounded,
                    color: Palette.warn,
                    size: 20,
                  ),
                  const SizedBox(width: 12),
                  Expanded(
                    child: Text(
                      client.lastError == null
                          ? 'Reconnecting…'
                          : 'Reconnecting… (${client.lastError})',
                      maxLines: 2,
                      overflow: TextOverflow.ellipsis,
                      style: const TextStyle(fontSize: 13),
                    ),
                  ),
                  TextButton(
                    onPressed: client.retryNow,
                    child: const Text('Retry now'),
                  ),
                ],
              ),
            ),
    );
  }
}

class _Connecting extends StatelessWidget {
  const _Connecting({super.key, required this.client});
  final RemoteClient client;

  @override
  Widget build(BuildContext context) {
    return Center(
      child: Padding(
        padding: const EdgeInsets.all(32),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            const SizedBox(
              width: 44,
              height: 44,
              child: CircularProgressIndicator(),
            ),
            const SizedBox(height: 24),
            Text(
              'Connecting to ${client.desktopName}',
              textAlign: TextAlign.center,
              style: Theme.of(context).textTheme.titleMedium,
            ),
            const SizedBox(height: 6),
            Text(
              client.lastError ?? client.endpoint?.displayAddress ?? '',
              textAlign: TextAlign.center,
              style: const TextStyle(color: Palette.textDim),
            ),
            const SizedBox(height: 28),
            Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                TextButton(
                  onPressed: () => client.disconnect(),
                  child: const Text('Choose another'),
                ),
                const SizedBox(width: 8),
                FilledButton.tonal(
                  onPressed: client.retryNow,
                  child: const Text('Retry now'),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}

class _SettingsSheet extends StatelessWidget {
  const _SettingsSheet();

  @override
  Widget build(BuildContext context) {
    final s = context.services;
    return SafeArea(
      child: ListenableBuilder(
        listenable: s.settings,
        builder: (context, _) => SingleChildScrollView(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              SwitchListTile(
                secondary: const Icon(Icons.volume_up_rounded),
                title: const Text('Volume keys control the TV'),
                subtitle: const Text('While connected'),
                value: s.settings.volumeKeys,
                onChanged: s.settings.setVolumeKeys,
              ),
              SwitchListTile(
                secondary: const Icon(Icons.touch_app_rounded),
                title: const Text('Touchpad instead of D-pad'),
                value: s.settings.touchpad,
                onChanged: s.settings.setTouchpad,
              ),
              if (s.client.isConnected)
                ListTile(
                  leading: const Icon(Icons.tv_rounded),
                  title: const Text('TV settings'),
                  subtitle: const Text('Everything in Luminance\'s Settings'),
                  trailing: const Icon(Icons.chevron_right_rounded),
                  onTap: () {
                    final nav = Navigator.of(context);
                    nav.pop();
                    openTvSettings(nav.context);
                  },
                ),
              if (s.client.isConnected)
                ListTile(
                  leading: const Icon(Icons.account_circle_rounded),
                  title: const Text('Profile picture'),
                  subtitle: const Text('For your Jellyfin account on the TV'),
                  onTap: () {
                    final nav = Navigator.of(context);
                    nav.pop();
                    sendProfilePicture(nav.context);
                  },
                ),
              const Divider(height: 24),
              const UpdateTile(),
              ListTile(
                leading: const Icon(Icons.swap_horiz_rounded),
                title: const Text('Switch desktop'),
                onTap: () {
                  Navigator.pop(context);
                  s.client.disconnect();
                },
              ),
              ListTile(
                leading: const Icon(Icons.link_off_rounded, color: Palette.bad),
                title: const Text('Forget pairing'),
                subtitle: const Text('Pair again with a new PIN'),
                onTap: () {
                  Navigator.pop(context);
                  s.client.unpair();
                },
              ),
              const SizedBox(height: 8),
            ],
          ),
        ),
      ),
    );
  }
}
