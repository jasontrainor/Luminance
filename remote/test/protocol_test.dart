import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:luminance_remote/connection/endpoint.dart';
import 'package:luminance_remote/protocol/messages.dart';

/// Shared examples live next to the Rust side: ../protocol/examples.
final examplesDir = Directory('../protocol/examples');
final schemaFile = File('../protocol/schema.json');

const expectedClass = <String, Type>{
  'hello': Hello,
  'pair_request': PairRequest,
  'pair_confirm': PairConfirm,
  'ping': Ping,
  'nav': Nav,
  'text': TextInput,
  'playback': Playback,
  'set_volume': SetVolume,
  'set_mute': SetMute,
  'set_audio_preset': SetAudioPreset,
  'set_audio_track': SetAudioTrack,
  'set_subtitle_track': SetSubtitleTrack,
  'browse': Browse,
  'details': DetailsRequest,
  'settings': SettingsRequest,
  'settings_change': SettingsChange,
  'playback_info': PlaybackInfoRequest,
  'sound': SoundRequest,
  'set_sound': SetSound,
  'set_profile_image': SetProfileImage,
  'play_item': PlayItem,
  'get_state': GetState,
  'welcome': Welcome,
  'pair_prompt': PairPrompt,
  'paired': Paired,
  'state': DesktopState,
  'browse_result': BrowseResult,
  'details_result': DetailsResult,
  'settings_result': SettingsResult,
  'playback_info_result': PlaybackInfoResult,
  'sound_result': SoundResult,
  'profile_image_result': ProfileImageResult,
  'error': ErrorMessage,
  'pong': Pong,
};

/// Drops null-valued keys (optional fields may be omitted or null).
Object? normalize(Object? v) {
  if (v is Map) {
    return {
      for (final e in v.entries)
        if (e.value != null) e.key as String: normalize(e.value),
    };
  }
  if (v is List) return v.map(normalize).toList();
  if (v is num) return v.toDouble();
  return v;
}

void main() {
  final files =
      examplesDir
          .listSync()
          .whereType<File>()
          .where((f) => f.path.endsWith('.json'))
          .toList()
        ..sort((a, b) => a.path.compareTo(b.path));

  test('examples directory is found', () {
    expect(
      files,
      isNotEmpty,
      reason: 'no examples in ${examplesDir.absolute.path}',
    );
  });

  test('every message type in schema.json has an example and a Dart class', () {
    final schema =
        jsonDecode(schemaFile.readAsStringSync()) as Map<String, dynamic>;
    final refs = (schema['oneOf'] as List)
        .map((e) => (e as Map)[r'$ref'] as String)
        .map((r) => r.split('/').last)
        .toSet();
    final names = files
        .map((f) => f.uri.pathSegments.last.replaceAll('.json', ''))
        .toSet();
    expect(names, containsAll(refs));
    expect(expectedClass.keys.toSet(), equals(refs));
  });

  for (final f in files) {
    final type = f.uri.pathSegments.last.replaceAll('.json', '');
    test('example $type parses and round-trips', () {
      final raw = jsonDecode(f.readAsStringSync());
      final msg = Message.fromJson(raw);
      expect(msg.type, type);
      expect(
        msg.runtimeType,
        expectedClass[type],
        reason: '$type parsed as ${msg.runtimeType}',
      );
      final out = jsonDecode(jsonEncode(msg.toJson()));
      expect(normalize(out), equals(normalize(raw)));
      // And parsing our own output gives the same again.
      final again = Message.fromJson(out).toJson();
      expect(normalize(jsonDecode(jsonEncode(again))), equals(normalize(raw)));
    });
  }

  group('parsing details', () {
    test('state example fields', () {
      final s = Message.fromJson(
        jsonDecode(File('${examplesDir.path}/state.json').readAsStringSync()),
      ) as DesktopState;
      final np = s.nowPlaying!;
      expect(s.screen, Screens.player);
      expect(np.audioPreset, AudioPreset.night);
      expect(np.duration, 661.0);
      expect(np.audioTracks.single.selected, isTrue);
      expect(np.subtitleTracks.single.index, 3);
    });

    test('state with null now_playing', () {
      final s = Message.fromJson({
        'type': 'state',
        'screen': 'home',
        'now_playing': null,
      }) as DesktopState;
      expect(s.nowPlaying, isNull);
    });

    test('unknown type and unknown fields are tolerated', () {
      final m = Message.fromJson({'type': 'future_thing', 'x': 1});
      expect(m, isA<UnknownMessage>());
      final p = Message.fromJson({'type': 'pong', 'extra': true});
      expect(p, isA<Pong>());
    });

    test('integer-valued numbers are accepted for doubles', () {
      final s = Message.fromJson({
        'type': 'state',
        'screen': 'player',
        'now_playing': {
          'item_id': 'x',
          'title': 't',
          'position': 3,
          'duration': 10,
          'paused': true,
          'volume': 40,
          'muted': false,
          'audio_preset': 'dialog_boost',
          'audio_tracks': [],
          'subtitle_tracks': [],
        },
      }) as DesktopState;
      expect(s.nowPlaying!.position, 3.0);
      expect(s.nowPlaying!.audioPreset, AudioPreset.dialogBoost);
    });

    test('malformed known message throws ProtocolException', () {
      expect(
        () => Message.fromJson({'type': 'paired'}),
        throwsA(isA<ProtocolException>()),
      );
      expect(
        () => Message.fromJson({'type': 'nav', 'action': 'sideways'}),
        throwsA(isA<ProtocolException>()),
      );
      expect(() => Message.fromJson([1]), throwsA(isA<ProtocolException>()));
    });

    test('outgoing messages serialise as the schema expects', () {
      expect(const Playback(PlaybackAction.seekAbsolute, value: 90).toJson(), {
        'type': 'playback',
        'action': 'seek_absolute',
        'value': 90.0,
      });
      expect(const SetSubtitleTrack(null).toJson(), {
        'type': 'set_subtitle_track',
        'index': null,
      });
      expect(
        const SetAudioPreset(AudioPreset.dialogBoost).toJson()['preset'],
        'dialog_boost',
      );
    });
  });

  group('DesktopEndpoint.parse', () {
    test('host only uses the default port', () {
      final e = DesktopEndpoint.parse(' 192.168.1.20 ')!;
      expect(e.host, '192.168.1.20');
      expect(e.port, 47800);
      expect(e.wsUri.toString(), 'ws://192.168.1.20:47800/ws');
    });
    test('host:port', () {
      final e = DesktopEndpoint.parse('tv.local:5000')!;
      expect((e.host, e.port), ('tv.local', 5000));
    });
    test('IPv6', () {
      final e = DesktopEndpoint.parse('[fe80::1]:47801')!;
      expect((e.host, e.port), ('fe80::1', 47801));
      expect(e.address, '[fe80::1]:47801');
    });
    test('scheme and path are stripped', () {
      final e = DesktopEndpoint.parse('ws://10.0.0.5:47800/ws')!;
      expect((e.host, e.port), ('10.0.0.5', 47800));
    });
    test('scoped link-local IPv6 (from Android NSD) gives a valid URI', () {
      const e = DesktopEndpoint(
        host: 'fe80::26f1:506f:370b:b088%wlan0',
        port: 47811,
      );
      expect(
        e.wsUri.toString(),
        'ws://[fe80::26f1:506f:370b:b088%25wlan0]:47811/ws',
      );
      expect(e.wsUri.port, 47811);
      expect(e.isLinkLocal, isTrue);
      expect(e.displayAddress, isNull);
      expect(
        const DesktopEndpoint(host: '10.0.0.2').displayAddress,
        '10.0.0.2:47800',
      );
    });
    test('garbage is rejected', () {
      expect(DesktopEndpoint.parse(''), isNull);
      expect(DesktopEndpoint.parse('host:notaport'), isNull);
      expect(DesktopEndpoint.parse('host:99999'), isNull);
    });
  });
}
