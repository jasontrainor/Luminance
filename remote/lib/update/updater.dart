import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:material_ui/material_ui.dart';

import '../branding.dart';
import '../connection/store.dart';
import '../platform.dart';

/// A newer release on GitHub.
class UpdateInfo {
  const UpdateInfo({
    required this.version,
    required this.apkUrl,
    required this.size,
    required this.notes,
    required this.pageUrl,
  });
  final String version;
  final String apkUrl;
  final int size;
  final String notes;
  final String pageUrl;
}

/// Compares dotted versions ("1.2.10" > "1.2.9"). Missing parts count as 0.
int compareVersions(String a, String b) {
  List<int> parts(String v) =>
      v.split('+').first.split('.').map((p) => int.tryParse(p) ?? 0).toList();
  final x = parts(a), y = parts(b);
  for (var i = 0; i < 3; i++) {
    final d = (i < x.length ? x[i] : 0) - (i < y.length ? y[i] : 0);
    if (d != 0) return d.sign;
  }
  return 0;
}

/// Picks the newest remote release with an APK from a GitHub `/releases` response, if
/// it's newer than [current]. Drafts, pre-releases and desktop releases are skipped.
UpdateInfo? newestUpdate(List<dynamic> releases, String current) {
  UpdateInfo? best;
  for (final r in releases.whereType<Map<String, dynamic>>()) {
    if (r['draft'] == true || r['prerelease'] == true) continue;
    final tag = r['tag_name'] as String? ?? '';
    if (!tag.startsWith(kReleaseTagPrefix)) continue;
    final version = tag.substring(kReleaseTagPrefix.length);
    if (!RegExp(r'^\d+\.\d+\.\d+$').hasMatch(version)) continue;
    final apk = (r['assets'] as List<dynamic>? ?? [])
        .whereType<Map<String, dynamic>>()
        .where((a) => (a['name'] as String? ?? '').endsWith('.apk'))
        .firstOrNull;
    if (apk == null) continue;
    if (compareVersions(version, current) <= 0) continue;
    if (best != null && compareVersions(version, best.version) <= 0) continue;
    best = UpdateInfo(
      version: version,
      apkUrl: apk['browser_download_url'] as String,
      size: (apk['size'] as num?)?.toInt() ?? 0,
      notes: (r['body'] as String? ?? '').trim(),
      pageUrl: r['html_url'] as String? ?? '',
    );
  }
  return best;
}

enum UpdatePhase {
  idle,
  checking,
  downloading,
  installing,
  needsPermission,
  failed,
}

/// Checks GitHub releases for a newer remote and installs it.
class Updater extends ChangeNotifier {
  Updater({required this.store, PlatformBridge? platform})
    : _platform = platform ?? PlatformBridge.instance;

  final RemoteStore store;
  final PlatformBridge _platform;

  /// How often the automatic check runs.
  static const checkEvery = Duration(hours: 12);

  String currentVersion = '';
  UpdateInfo? available;
  UpdatePhase phase = UpdatePhase.idle;
  double progress = 0;
  String? message;
  bool dismissed = false;

  Future<void> init() async {
    currentVersion = await _platform.appVersion();
    notifyListeners();
  }

  /// Automatic check, at most every [checkEvery].
  Future<void> checkIfDue() async {
    final last =
        int.tryParse(await store.getString('update_checked') ?? '') ?? 0;
    final since = DateTime.now().millisecondsSinceEpoch - last;
    if (since >= checkEvery.inMilliseconds) await check();
  }

  /// Asks GitHub for the newest release. [manual] reports "up to date" too.
  Future<void> check({bool manual = false}) async {
    if (phase == UpdatePhase.checking || phase == UpdatePhase.downloading) {
      return;
    }
    phase = UpdatePhase.checking;
    message = null;
    notifyListeners();
    final http = HttpClient()..connectionTimeout = const Duration(seconds: 10);
    try {
      final req = await http.getUrl(
        Uri.parse(
          'https://api.github.com/repos/$kReleasesRepo/releases?per_page=30',
        ),
      );
      req.headers.set('Accept', 'application/vnd.github+json');
      req.headers.set('User-Agent', 'Luminance-Remote');
      final res = await req.close().timeout(const Duration(seconds: 15));
      final body = await res.transform(utf8.decoder).join();
      if (res.statusCode == 404) {
        throw const HttpException('No public releases found');
      }
      if (res.statusCode != 200) {
        throw HttpException('GitHub answered ${res.statusCode}');
      }
      available = newestUpdate(
        jsonDecode(body) as List<dynamic>,
        currentVersion,
      );
      if (available != null) dismissed = false;
      await store.setString(
        'update_checked',
        '${DateTime.now().millisecondsSinceEpoch}',
      );
      phase = UpdatePhase.idle;
      if (manual && available == null) {
        message = 'You have the latest version ($currentVersion).';
      }
    } catch (e) {
      phase = manual ? UpdatePhase.failed : UpdatePhase.idle;
      message = manual ? "Couldn't check for updates: ${_short(e)}" : null;
    } finally {
      http.close();
      notifyListeners();
    }
  }

  /// Downloads the update and opens the installer.
  Future<void> install() async {
    final u = available;
    if (u == null || phase == UpdatePhase.downloading) return;
    final dir = await _platform.updatesDir();
    if (dir == null) return _fail('No place to save the update');
    final file = File('$dir/luminance-remote-${u.version}.apk');
    // A finished earlier download (e.g. before the permission was granted) is reused.
    if (!(await file.exists()) ||
        (u.size > 0 && await file.length() != u.size)) {
      phase = UpdatePhase.downloading;
      progress = 0;
      message = null;
      notifyListeners();
      final http = HttpClient()
        ..connectionTimeout = const Duration(seconds: 15);
      final part = File('${file.path}.part');
      try {
        final req = await http.getUrl(Uri.parse(u.apkUrl));
        req.headers.set('User-Agent', 'Luminance-Remote');
        final res = await req.close();
        if (res.statusCode != 200) {
          throw HttpException('Download failed (${res.statusCode})');
        }
        final total = res.contentLength > 0 ? res.contentLength : u.size;
        final sink = part.openWrite();
        var got = 0;
        await for (final chunk in res) {
          sink.add(chunk);
          got += chunk.length;
          if (total > 0) {
            progress = got / total;
            notifyListeners();
          }
        }
        await sink.close();
        await part.rename(file.path);
      } catch (e) {
        if (await part.exists()) await part.delete();
        return _fail('Download failed: ${_short(e)}');
      } finally {
        http.close();
      }
    }
    phase = UpdatePhase.installing;
    notifyListeners();
    try {
      final r = await _platform.installApk(file.path);
      phase = r == 'permission'
          ? UpdatePhase.needsPermission
          : UpdatePhase.idle;
      message = r == 'permission'
          ? 'Allow "Install unknown apps" for $kAppName, then tap Install again.'
          : null;
    } catch (e) {
      return _fail("Couldn't open the installer: ${_short(e)}");
    }
    notifyListeners();
  }

  void dismiss() {
    dismissed = true;
    notifyListeners();
  }

  void _fail(String m) {
    phase = UpdatePhase.failed;
    message = m;
    notifyListeners();
  }

  static String _short(Object e) {
    final s = e is HttpException ? e.message : e.toString();
    return s.length > 120 ? '${s.substring(0, 120)}…' : s;
  }
}
