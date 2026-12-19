import 'package:flutter_test/flutter_test.dart';
import 'package:luminance_remote/update/updater.dart';

Map<String, dynamic> release(
  String tag, {
  bool apk = true,
  bool draft = false,
  bool pre = false,
}) => {
  'tag_name': tag,
  'draft': draft,
  'prerelease': pre,
  'body': 'Notes for $tag',
  'html_url': 'https://github.com/x/y/releases/tag/$tag',
  'assets': [
    if (apk)
      {
        'name': 'luminance-remote-${tag.split('v').last}.apk',
        'browser_download_url': 'https://example.com/$tag.apk',
        'size': 1234,
      },
    {
      'name': 'notes.txt',
      'browser_download_url': 'https://example.com/n',
      'size': 1,
    },
  ],
};

void main() {
  test('compares versions numerically', () {
    expect(compareVersions('1.2.10', '1.2.9'), 1);
    expect(compareVersions('1.0.0', '1.0.0+5'), 0);
    expect(compareVersions('0.9.9', '1.0.0'), -1);
    expect(compareVersions('2', '1.9.9'), 1);
  });

  test('picks the newest remote release with an APK', () {
    final u = newestUpdate([
      release('remote-v1.0.1'),
      release('remote-v1.2.0'),
      release('remote-v1.3.0', apk: false),
      release('remote-v1.4.0', draft: true),
      release('remote-v1.5.0', pre: true),
      release('desktop-v9.0.0'),
      release('remote-vbad'),
    ], '1.0.0');
    expect(u?.version, '1.2.0');
    expect(u?.apkUrl, 'https://example.com/remote-v1.2.0.apk');
    expect(u?.size, 1234);
  });

  test('nothing when up to date', () {
    expect(newestUpdate([release('remote-v1.0.0')], '1.0.0'), isNull);
    expect(newestUpdate([], '1.0.0'), isNull);
  });
}
