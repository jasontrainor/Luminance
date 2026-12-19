import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:nsd/nsd.dart' as nsd;

import '../branding.dart';
import 'endpoint.dart';

/// Browses mDNS for desktops (`_luminance._tcp`) and keeps a live list.
///
/// The `nsd` plugin uses Android's NsdManager and takes the Wi-Fi multicast
/// lock itself while discovery runs.
class DesktopDiscovery extends ChangeNotifier {
  nsd.Discovery? _discovery;
  final Map<String, DesktopEndpoint> _found = {};
  bool _running = false;
  String? _error;

  List<DesktopEndpoint> get desktops {
    final list = _found.values.toList()
      ..sort(
        (a, b) =>
            a.displayName.toLowerCase().compareTo(b.displayName.toLowerCase()),
      );
    return list;
  }

  bool get running => _running;
  String? get error => _error;

  Future<void> start() async {
    if (_running) return;
    _running = true;
    _error = null;
    notifyListeners();
    try {
      final d = await nsd.startDiscovery(
        kServiceType,
        ipLookupType: nsd.IpLookupType.any,
      );
      if (!_running) {
        await nsd.stopDiscovery(d);
        return;
      }
      _discovery = d;
      d.addServiceListener(_onService);
      for (final s in d.services) {
        _onService(s, nsd.ServiceStatus.found);
      }
    } catch (e) {
      _running = false;
      _error = 'Discovery failed: $e';
      notifyListeners();
    }
  }

  Future<void> stop() async {
    _running = false;
    final d = _discovery;
    _discovery = null;
    if (d != null) {
      try {
        await nsd.stopDiscovery(d);
      } catch (_) {}
    }
    notifyListeners();
  }

  Future<void> restart() async {
    await stop();
    _found.clear();
    await start();
  }

  void _onService(nsd.Service s, nsd.ServiceStatus status) {
    final key = s.name ?? '';
    if (status == nsd.ServiceStatus.lost) {
      if (_found.remove(key) != null) notifyListeners();
      return;
    }
    final ep = endpointFromService(s);
    if (ep == null) return;
    _found[key] = ep;
    notifyListeners();
  }

  @override
  void dispose() {
    stop();
    super.dispose();
  }
}

/// Builds an endpoint from a resolved service. Prefers an IPv4 address
/// (Android's resolver can't look up `.local` host names from Dart).
@visibleForTesting
DesktopEndpoint? endpointFromService(nsd.Service s) {
  final port = s.port;
  if (port == null) return null;
  final addrs = s.addresses ?? const <InternetAddress>[];
  InternetAddress? pick;
  for (final a in addrs) {
    if (a.type == InternetAddressType.IPv4) {
      pick = a;
      break;
    }
  }
  // Then a routable IPv6 address, then anything (a scoped link-local address
  // such as fe80::1%wlan0 still works on the same network).
  pick ??= addrs.where((a) => !a.isLinkLocal).firstOrNull ?? addrs.firstOrNull;
  final host = pick?.address ?? s.host;
  if (host == null || host.isEmpty) return null;
  String? txt(String k) {
    final v = s.txt?[k];
    if (v == null) return null;
    try {
      return utf8.decode(v);
    } catch (_) {
      return null;
    }
  }

  return DesktopEndpoint(
    host: host,
    port: port,
    id: txt('id'),
    name: txt('name') ?? s.name,
  );
}
