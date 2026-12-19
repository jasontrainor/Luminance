import '../branding.dart';

/// Where a desktop can be reached.
class DesktopEndpoint {
  const DesktopEndpoint({
    required this.host,
    this.port = kDefaultPort,
    this.id,
    this.name,
  });

  final String host;
  final int port;

  /// Desktop instance id from the mDNS TXT record, when known.
  final String? id;

  /// Display name (TXT `name`, or the `welcome` name).
  final String? name;

  /// "host:port", with IPv6 hosts in brackets.
  String get address {
    final h = host.contains(':') && !host.startsWith('[') ? '[$host]' : host;
    return '$h:$port';
  }

  String get displayName => (name == null || name!.isEmpty) ? address : name!;

  /// Host:port for URIs. A scoped IPv6 address (`fe80::1%wlan0`, which is what
  /// Android's resolver often reports) needs its `%` encoded as `%25`.
  String get _uriAuthority {
    if (!host.contains(':')) return '$host:$port';
    final h = host.startsWith('[') ? host.substring(1, host.length - 1) : host;
    return '[${h.replaceAll('%', '%25')}]:$port';
  }

  /// True for an IPv6 link-local address, which only works on this network
  /// interface; such an address is shown as the name only.
  bool get isLinkLocal => host.toLowerCase().startsWith('fe80:');

  /// Address for display ("192.168.1.20:47800"), or null if it's not useful
  /// to show (link-local IPv6).
  String? get displayAddress => isLinkLocal ? null : address;

  Uri get wsUri => Uri.parse('ws://$_uriAuthority/ws');
  Uri get httpBase => Uri.parse('http://$_uriAuthority');

  /// Key under which this desktop's pairing token is stored. Prefer the
  /// desktop id (stable across IP changes); fall back to the address.
  String get storageKey =>
      id != null && id!.isNotEmpty ? 'id:$id' : 'addr:$address';

  DesktopEndpoint copyWith({String? name, String? id}) => DesktopEndpoint(
    host: host,
    port: port,
    id: id ?? this.id,
    name: name ?? this.name,
  );

  /// Parses user input like `192.168.1.20`, `tv.local:47800`, `[fe80::1]:47800`.
  /// Returns null if it doesn't look like an address.
  static DesktopEndpoint? parse(String input) {
    var s = input.trim();
    if (s.isEmpty) return null;
    s = s.replaceFirst(RegExp(r'^(ws|http)s?://'), '');
    s = s.split('/').first;
    String host;
    int port = kDefaultPort;
    if (s.startsWith('[')) {
      final end = s.indexOf(']');
      if (end < 0) return null;
      host = s.substring(1, end);
      final rest = s.substring(end + 1);
      if (rest.startsWith(':')) {
        final p = int.tryParse(rest.substring(1));
        if (p == null) return null;
        port = p;
      } else if (rest.isNotEmpty) {
        return null;
      }
    } else if (':'.allMatches(s).length == 1) {
      final i = s.indexOf(':');
      host = s.substring(0, i);
      final p = int.tryParse(s.substring(i + 1));
      if (p == null) return null;
      port = p;
    } else {
      host = s; // plain host, or bare IPv6
    }
    if (host.isEmpty || port < 1 || port > 65535) return null;
    if (host.contains(RegExp(r'\s'))) return null;
    return DesktopEndpoint(host: host, port: port);
  }

  Map<String, dynamic> toJson() => {
    'host': host,
    'port': port,
    'id': id,
    'name': name,
  };

  static DesktopEndpoint? fromJson(Map<String, dynamic>? j) {
    if (j == null || j['host'] is! String) return null;
    return DesktopEndpoint(
      host: j['host'] as String,
      port: (j['port'] as num?)?.toInt() ?? kDefaultPort,
      id: j['id'] as String?,
      name: j['name'] as String?,
    );
  }

  @override
  bool operator ==(Object other) =>
      other is DesktopEndpoint && other.host == host && other.port == port;

  @override
  int get hashCode => Object.hash(host, port);

  @override
  String toString() => 'DesktopEndpoint($displayName @ $address)';
}
