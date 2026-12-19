import 'dart:convert';
import 'dart:math';

import 'package:shared_preferences/shared_preferences.dart';

import 'endpoint.dart';

/// Persistent remote settings: device id, pairing tokens, last desktop.
abstract class RemoteStore {
  Future<String> deviceId();
  Future<String?> token(DesktopEndpoint desktop);
  Future<void> saveToken(DesktopEndpoint desktop, String token);
  Future<void> clearToken(DesktopEndpoint desktop);
  Future<DesktopEndpoint?> lastDesktop();
  Future<void> saveLastDesktop(DesktopEndpoint? desktop);

  /// Generic small settings (UI preferences).
  Future<String?> getString(String key);
  Future<void> setString(String key, String value);
}

String newDeviceId() {
  final r = Random.secure();
  final bytes = List<int>.generate(16, (_) => r.nextInt(256));
  return bytes.map((b) => b.toRadixString(16).padLeft(2, '0')).join();
}

/// Tokens are saved under the desktop id (if known) and under its address, and
/// looked up in that order, so a desktop added by hand still matches once it's
/// later found over mDNS (and vice versa).
List<String> _tokenKeys(DesktopEndpoint d) => [
      if (d.id != null && d.id!.isNotEmpty) 'token.id:${d.id}',
      'token.addr:${d.address}',
    ];

class PrefsStore implements RemoteStore {
  PrefsStore(this._prefs);
  final SharedPreferencesAsync _prefs;

  static PrefsStore create() => PrefsStore(SharedPreferencesAsync());

  @override
  Future<String> deviceId() async {
    var id = await _prefs.getString('device_id');
    if (id == null) {
      id = newDeviceId();
      await _prefs.setString('device_id', id);
    }
    return id;
  }

  @override
  Future<String?> token(DesktopEndpoint d) async {
    for (final k in _tokenKeys(d)) {
      final t = await _prefs.getString(k);
      if (t != null) return t;
    }
    return null;
  }

  @override
  Future<void> saveToken(DesktopEndpoint d, String token) async {
    for (final k in _tokenKeys(d)) {
      await _prefs.setString(k, token);
    }
  }

  @override
  Future<void> clearToken(DesktopEndpoint d) async {
    for (final k in _tokenKeys(d)) {
      await _prefs.remove(k);
    }
  }

  @override
  Future<DesktopEndpoint?> lastDesktop() async {
    final s = await _prefs.getString('last_desktop');
    if (s == null) return null;
    try {
      return DesktopEndpoint.fromJson(jsonDecode(s) as Map<String, dynamic>);
    } catch (_) {
      return null;
    }
  }

  @override
  Future<void> saveLastDesktop(DesktopEndpoint? d) async {
    if (d == null) {
      await _prefs.remove('last_desktop');
    } else {
      await _prefs.setString('last_desktop', jsonEncode(d.toJson()));
    }
  }

  @override
  Future<String?> getString(String key) => _prefs.getString('ui.$key');

  @override
  Future<void> setString(String key, String value) =>
      _prefs.setString('ui.$key', value);
}

/// In-memory store, for tests.
class MemoryStore implements RemoteStore {
  MemoryStore({String? deviceId}) : _deviceId = deviceId ?? newDeviceId();
  final String _deviceId;
  final Map<String, String> values = {};
  DesktopEndpoint? last;

  @override
  Future<String> deviceId() async => _deviceId;

  @override
  Future<String?> token(DesktopEndpoint d) async {
    for (final k in _tokenKeys(d)) {
      if (values[k] != null) return values[k];
    }
    return null;
  }

  @override
  Future<void> saveToken(DesktopEndpoint d, String token) async {
    for (final k in _tokenKeys(d)) {
      values[k] = token;
    }
  }

  @override
  Future<void> clearToken(DesktopEndpoint d) async {
    for (final k in _tokenKeys(d)) {
      values.remove(k);
    }
  }

  @override
  Future<DesktopEndpoint?> lastDesktop() async => last;

  @override
  Future<void> saveLastDesktop(DesktopEndpoint? d) async => last = d;

  @override
  Future<String?> getString(String key) async => values['ui.$key'];

  @override
  Future<void> setString(String key, String value) async =>
      values['ui.$key'] = value;
}
