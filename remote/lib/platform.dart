import 'dart:async';

import 'package:flutter/services.dart';

/// Talks to MainActivity.kt over the "luminance/platform" channel.
class PlatformBridge {
  PlatformBridge._() {
    _ch.setMethodCallHandler((call) async {
      if (call.method == 'volumeKey') {
        _volumeKeys.add(call.arguments == 'up' ? 1 : -1);
      }
      return null;
    });
  }

  static final PlatformBridge instance = PlatformBridge._();

  static const _ch = MethodChannel('luminance/platform');
  final _volumeKeys = StreamController<int>.broadcast();
  bool _intercepting = false;

  /// +1 for volume up, -1 for volume down (only while intercepting).
  Stream<int> get volumeKeys => _volumeKeys.stream;

  Future<String> deviceName() async {
    try {
      final n = await _ch.invokeMethod<String>('deviceName');
      if (n != null && n.trim().isNotEmpty) return n.trim();
    } catch (_) {}
    return 'Android phone';
  }

  /// While on, the phone's volume keys control the desktop volume.
  Future<void> setInterceptVolumeKeys(bool on) async {
    if (on == _intercepting) return;
    _intercepting = on;
    try {
      await _ch.invokeMethod<void>('setInterceptVolumeKeys', on);
    } catch (_) {}
  }

  /// Opens a web page in the app that handles it (IMDb) or the browser. False when
  /// nothing could.
  Future<bool> openUrl(String url) async {
    try {
      return await _ch.invokeMethod<bool>('openUrl', url) ?? false;
    } catch (_) {
      return false;
    }
  }

  /// This app's version name, e.g. "1.0.0".
  Future<String> appVersion() async {
    try {
      return await _ch.invokeMethod<String>('appVersion') ?? '0.0.0';
    } catch (_) {
      return '0.0.0';
    }
  }

  /// Folder for a downloaded update (shared with the installer).
  Future<String?> updatesDir() async {
    try {
      return await _ch.invokeMethod<String>('updatesDir');
    } catch (_) {
      return null;
    }
  }

  /// Opens Android's installer for [path]. Returns "started", or "permission" when the
  /// user first has to allow installs from this app (the setting is opened for them).
  Future<String> installApk(String path) async {
    return await _ch.invokeMethod<String>('installApk', path) ?? 'started';
  }
}
