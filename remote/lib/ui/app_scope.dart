import 'package:material_ui/material_ui.dart';

import '../connection/discovery.dart';
import '../connection/remote_client.dart';
import '../connection/store.dart';
import '../update/updater.dart';

/// Small UI preferences, saved in the store.
class AppSettings extends ChangeNotifier {
  AppSettings(this._store);
  final RemoteStore _store;

  bool volumeKeys = true;
  bool touchpad = false;

  Future<void> load() async {
    volumeKeys = (await _store.getString('volume_keys')) != 'false';
    touchpad = (await _store.getString('touchpad')) == 'true';
  }

  void setVolumeKeys(bool v) {
    volumeKeys = v;
    _store.setString('volume_keys', '$v');
    notifyListeners();
  }

  void setTouchpad(bool v) {
    touchpad = v;
    _store.setString('touchpad', '$v');
    notifyListeners();
  }
}

class AppServices {
  AppServices({
    required this.client,
    required this.discovery,
    required this.store,
    required this.settings,
    Updater? updater,
  }) : updater = updater ?? Updater(store: store);
  final RemoteClient client;
  final DesktopDiscovery discovery;
  final RemoteStore store;
  final AppSettings settings;
  final Updater updater;
}

class AppScope extends InheritedWidget {
  const AppScope({super.key, required this.services, required super.child});
  final AppServices services;

  static AppServices of(BuildContext context) =>
      context.getInheritedWidgetOfExactType<AppScope>()!.services;

  @override
  bool updateShouldNotify(AppScope oldWidget) => services != oldWidget.services;
}

extension AppScopeX on BuildContext {
  AppServices get services => AppScope.of(this);
  RemoteClient get client => AppScope.of(this).client;
}
