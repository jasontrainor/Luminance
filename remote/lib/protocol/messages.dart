// Dart mirror of protocol/schema.json (protocol v1). One class per message
// type; every class has toJson(), and Message.fromJson() dispatches on "type".
//
// Optional fields are written out as explicit nulls, matching the shared
// examples. Unknown fields are ignored when parsing; an unknown "type" parses
// to [UnknownMessage].

typedef Json = Map<String, dynamic>;

/// Thrown when a frame is not a valid protocol message.
class ProtocolException implements Exception {
  ProtocolException(this.message);
  final String message;
  @override
  String toString() => 'ProtocolException: $message';
}

T _req<T>(Json j, String key) {
  final v = j[key];
  if (v is T) return v;
  throw ProtocolException('field "$key" missing or not ${T.toString()}');
}

double _reqNum(Json j, String key) => _req<num>(j, key).toDouble();
double? _optNum(Json j, String key) => (j[key] as num?)?.toDouble();
int? _optInt(Json j, String key) => (j[key] as num?)?.toInt();

// ---------------------------------------------------------------- enums

enum NavAction {
  up,
  down,
  left,
  right,
  select,
  back,
  home,
  menu;

  String get wire => name;
  static NavAction fromWire(String s) => NavAction.values.firstWhere(
    (e) => e.wire == s,
    orElse: () => throw ProtocolException('bad nav action "$s"'),
  );
}

enum PlaybackAction {
  playPause('play_pause'),
  play('play'),
  pause('pause'),
  stop('stop'),
  seekRelative('seek_relative'),
  seekAbsolute('seek_absolute'),
  next('next'),
  previous('previous');

  const PlaybackAction(this.wire);
  final String wire;
  static PlaybackAction fromWire(String s) => PlaybackAction.values.firstWhere(
    (e) => e.wire == s,
    orElse: () => throw ProtocolException('bad playback action "$s"'),
  );
}

enum AudioPreset {
  off('off'),
  normalize('normalize'),
  night('night'),
  dialogBoost('dialog_boost'),
  custom('custom');

  const AudioPreset(this.wire);
  final String wire;

  /// Unknown values (a newer desktop) read as [off] rather than failing.
  static AudioPreset fromWire(String? s) => AudioPreset.values.firstWhere(
    (e) => e.wire == s,
    orElse: () => AudioPreset.off,
  );
}

enum BrowsePath {
  home('home'),
  views('views'),
  items('items');

  const BrowsePath(this.wire);
  final String wire;
  static BrowsePath fromWire(String s) => BrowsePath.values.firstWhere(
    (e) => e.wire == s,
    orElse: () => throw ProtocolException('bad browse path "$s"'),
  );
}

/// Error codes from the desktop (kept as strings so new codes don't break us).
abstract final class ErrorCodes {
  static const notPaired = 'not_paired';
  static const badPin = 'bad_pin';
  static const pairingLocked = 'pairing_locked';
  static const unknownType = 'unknown_type';
  static const badRequest = 'bad_request';
  static const notFound = 'not_found';
  static const unavailable = 'unavailable';
  static const internal = 'internal';
}

/// Desktop screens reported in `state.screen`.
abstract final class Screens {
  static const home = 'home';
  static const library = 'library';
  static const item = 'item';
  static const player = 'player';
  static const settings = 'settings';
  static const login = 'login';
}

// ---------------------------------------------------------------- shared objects

class MediaItem {
  const MediaItem({
    required this.id,
    required this.name,
    required this.type,
    this.subtitle,
    this.year,
    this.runtimeSeconds,
    this.played,
    this.progress,
    required this.hasChildren,
    this.unplayed,
    this.index,
    this.overview,
  });

  final String id;
  final String name;

  /// Jellyfin item type: Movie, Series, Season, Episode, CollectionFolder, ...
  final String type;
  final String? subtitle;
  final int? year;
  final double? runtimeSeconds;
  final bool? played;

  /// 0–1 when partly watched.
  final double? progress;
  final bool hasChildren;

  /// Unwatched episodes of a show or season.
  final int? unplayed;

  /// Episode (or season) number.
  final int? index;

  /// The story; episodes only.
  final String? overview;

  bool get isResumable => (progress ?? 0) > 0 && (progress ?? 0) < 1;

  factory MediaItem.fromJson(Json j) => MediaItem(
    id: _req<String>(j, 'id'),
    name: _req<String>(j, 'name'),
    type: _req<String>(j, 'type'),
    subtitle: j['subtitle'] as String?,
    year: _optInt(j, 'year'),
    runtimeSeconds: _optNum(j, 'runtime_seconds'),
    played: j['played'] as bool?,
    progress: _optNum(j, 'progress'),
    hasChildren: _req<bool>(j, 'has_children'),
    unplayed: _optInt(j, 'unplayed'),
    index: _optInt(j, 'index'),
    overview: j['overview'] as String?,
  );

  Json toJson() => {
    'id': id,
    'name': name,
    'type': type,
    'subtitle': subtitle,
    'year': year,
    'runtime_seconds': runtimeSeconds,
    'played': played,
    'progress': progress,
    'has_children': hasChildren,
    'unplayed': unplayed,
    'index': index,
    'overview': overview,
  };
}

class BrowseRow {
  const BrowseRow({required this.title, required this.items});
  final String title;
  final List<MediaItem> items;

  factory BrowseRow.fromJson(Json j) => BrowseRow(
    title: _req<String>(j, 'title'),
    items: _req<List>(
      j,
      'items',
    ).map((e) => MediaItem.fromJson(e as Json)).toList(growable: false),
  );

  Json toJson() => {
    'title': title,
    'items': items.map((e) => e.toJson()).toList(),
  };
}

class Track {
  const Track({
    required this.index,
    required this.label,
    required this.selected,
  });
  final int index;
  final String label;
  final bool selected;

  factory Track.fromJson(Json j) => Track(
    index: _req<num>(j, 'index').toInt(),
    label: _req<String>(j, 'label'),
    selected: _req<bool>(j, 'selected'),
  );

  Json toJson() => {'index': index, 'label': label, 'selected': selected};
}

class NowPlaying {
  const NowPlaying({
    required this.itemId,
    required this.title,
    this.subtitle,
    required this.position,
    required this.duration,
    required this.paused,
    required this.volume,
    required this.muted,
    required this.audioPreset,
    required this.audioTracks,
    required this.subtitleTracks,
  });

  final String itemId;
  final String title;
  final String? subtitle;

  /// Seconds.
  final double position;
  final double duration;
  final bool paused;

  /// 0–100.
  final int volume;
  final bool muted;
  final AudioPreset audioPreset;
  final List<Track> audioTracks;
  final List<Track> subtitleTracks;

  factory NowPlaying.fromJson(Json j) => NowPlaying(
    itemId: _req<String>(j, 'item_id'),
    title: _req<String>(j, 'title'),
    subtitle: j['subtitle'] as String?,
    position: _reqNum(j, 'position'),
    duration: _reqNum(j, 'duration'),
    paused: _req<bool>(j, 'paused'),
    volume: _req<num>(j, 'volume').toInt(),
    muted: _req<bool>(j, 'muted'),
    audioPreset: AudioPreset.fromWire(j['audio_preset'] as String?),
    audioTracks: _req<List>(
      j,
      'audio_tracks',
    ).map((e) => Track.fromJson(e as Json)).toList(growable: false),
    subtitleTracks: _req<List>(
      j,
      'subtitle_tracks',
    ).map((e) => Track.fromJson(e as Json)).toList(growable: false),
  );

  Json toJson() => {
    'item_id': itemId,
    'title': title,
    'subtitle': subtitle,
    'position': position,
    'duration': duration,
    'paused': paused,
    'volume': volume,
    'muted': muted,
    'audio_preset': audioPreset.wire,
    'audio_tracks': audioTracks.map((e) => e.toJson()).toList(),
    'subtitle_tracks': subtitleTracks.map((e) => e.toJson()).toList(),
  };

  NowPlaying copyWith({
    double? position,
    bool? paused,
    int? volume,
    bool? muted,
    AudioPreset? audioPreset,
  }) => NowPlaying(
    itemId: itemId,
    title: title,
    subtitle: subtitle,
    position: position ?? this.position,
    duration: duration,
    paused: paused ?? this.paused,
    volume: volume ?? this.volume,
    muted: muted ?? this.muted,
    audioPreset: audioPreset ?? this.audioPreset,
    audioTracks: audioTracks,
    subtitleTracks: subtitleTracks,
  );
}

// ---------------------------------------------------------------- messages

sealed class Message {
  const Message();

  /// The wire `type`.
  String get type;

  Json toJson();

  /// Parses one decoded frame. Throws [ProtocolException] on a malformed known
  /// message; returns [UnknownMessage] for a type this remote doesn't know.
  static Message fromJson(Object? decoded) {
    if (decoded is! Map) throw ProtocolException('frame is not an object');
    final j = decoded.cast<String, dynamic>();
    final type = j['type'];
    if (type is! String) throw ProtocolException('missing "type"');
    try {
      return switch (type) {
        'hello' => Hello.fromJson(j),
        'pair_request' => const PairRequest(),
        'pair_confirm' => PairConfirm(pin: _req<String>(j, 'pin')),
        'ping' => const Ping(),
        'nav' => Nav(NavAction.fromWire(_req<String>(j, 'action'))),
        'text' => TextInput(
          _req<String>(j, 'text'),
          submit: j['submit'] as bool? ?? false,
        ),
        'playback' => Playback(
          PlaybackAction.fromWire(_req<String>(j, 'action')),
          value: _optNum(j, 'value'),
        ),
        'set_volume' => SetVolume(_req<num>(j, 'level').toInt()),
        'set_mute' => SetMute(_req<bool>(j, 'muted')),
        'set_audio_preset' => SetAudioPreset(
          AudioPreset.fromWire(_req<String>(j, 'preset')),
        ),
        'set_audio_track' => SetAudioTrack(_req<num>(j, 'index').toInt()),
        'set_subtitle_track' => SetSubtitleTrack(_optInt(j, 'index')),
        'browse' => Browse.fromJson(j),
        'settings' => SettingsRequest(
          requestId: _req<String>(j, 'request_id'),
          page: j['page'] as String?,
        ),
        'settings_change' => SettingsChange(
          requestId: _req<String>(j, 'request_id'),
          page: _req<String>(j, 'page'),
          id: _req<String>(j, 'id'),
          value: j['value'] as String?,
        ),
        'details' => DetailsRequest(
          requestId: _req<String>(j, 'request_id'),
          itemId: _req<String>(j, 'item_id'),
          played: j['played'] as bool?,
          favorite: j['favorite'] as bool?,
        ),
        'playback_info' => PlaybackInfoRequest(
          requestId: _req<String>(j, 'request_id'),
        ),
        'sound' => SoundRequest(requestId: _req<String>(j, 'request_id')),
        'set_sound' => SetSound(
          requestId: _req<String>(j, 'request_id'),
          values: {
            for (final e in ((j['values'] as Map?) ?? const {}).entries)
              e.key as String: (e.value as num).toDouble(),
          },
          reset: j['reset'] as String?,
          profile: j['profile'] as String?,
          action: j['action'] as String?,
          name: j['name'] as String?,
          bypass: j['bypass'] as bool?,
        ),
        'set_profile_image' => SetProfileImage(
          requestId: _req<String>(j, 'request_id'),
          data: _req<String>(j, 'data'),
          contentType: _req<String>(j, 'content_type'),
        ),
        'play_item' => PlayItem(
          itemId: _req<String>(j, 'item_id'),
          resume: _req<bool>(j, 'resume'),
        ),
        'get_state' => const GetState(),
        'welcome' => Welcome(
          proto: _req<num>(j, 'proto').toInt(),
          name: _req<String>(j, 'name'),
          paired: _req<bool>(j, 'paired'),
        ),
        'pair_prompt' => const PairPrompt(),
        'paired' => Paired(_req<String>(j, 'token')),
        'state' => DesktopState.fromJson(j),
        'browse_result' => BrowseResult.fromJson(j),
        'details_result' => DetailsResult.fromJson(j),
        'settings_result' => SettingsResult.fromJson(j),
        'playback_info_result' => PlaybackInfoResult.fromJson(j),
        'sound_result' => SoundResult.fromJson(j),
        'profile_image_result' => ProfileImageResult(
          requestId: _req<String>(j, 'request_id'),
          message: _req<String>(j, 'message'),
        ),
        'error' => ErrorMessage(
          code: _req<String>(j, 'code'),
          message: (j['message'] as String?) ?? '',
          requestId: j['request_id'] as String?,
        ),
        'pong' => const Pong(),
        _ => UnknownMessage(type, j),
      };
    } on TypeError catch (e) {
      throw ProtocolException('bad "$type" message: $e');
    }
  }
}

// ----- remote -> desktop

class Hello extends Message {
  const Hello({required this.deviceId, required this.deviceName, this.token});
  final String deviceId;
  final String deviceName;
  final String? token;

  factory Hello.fromJson(Json j) => Hello(
    deviceId: _req<String>(j, 'device_id'),
    deviceName: _req<String>(j, 'device_name'),
    token: j['token'] as String?,
  );

  @override
  String get type => 'hello';
  @override
  Json toJson() => {
    'type': type,
    'device_id': deviceId,
    'device_name': deviceName,
    'token': token,
  };
}

class PairRequest extends Message {
  const PairRequest();
  @override
  String get type => 'pair_request';
  @override
  Json toJson() => {'type': type};
}

class PairConfirm extends Message {
  const PairConfirm({required this.pin});
  final String pin;
  @override
  String get type => 'pair_confirm';
  @override
  Json toJson() => {'type': type, 'pin': pin};
}

class Ping extends Message {
  const Ping();
  @override
  String get type => 'ping';
  @override
  Json toJson() => {'type': type};
}

class Nav extends Message {
  const Nav(this.action);
  final NavAction action;
  @override
  String get type => 'nav';
  @override
  Json toJson() => {'type': type, 'action': action.wire};
}

/// The `text` message (named TextInput to avoid clashing with Flutter's Text):
/// replaces the text of the field in use; [submit] accepts it, like Enter.
class TextInput extends Message {
  const TextInput(this.text, {this.submit = false});
  final String text;
  final bool submit;
  @override
  String get type => 'text';
  @override
  Json toJson() => {'type': type, 'text': text, 'submit': submit};
}

/// A text field in use on the desktop (`state.text_field`).
class TextFieldState {
  const TextFieldState({
    required this.label,
    required this.text,
    required this.secret,
  });

  /// What it's for: "Search", "Password", "New playlist's name".
  final String label;
  final String text;

  /// Type it hidden (passwords).
  final bool secret;

  factory TextFieldState.fromJson(Json j) => TextFieldState(
    label: _req<String>(j, 'label'),
    text: _req<String>(j, 'text'),
    secret: j['secret'] as bool? ?? false,
  );

  Json toJson() => {'label': label, 'text': text, 'secret': secret};
}

class Playback extends Message {
  const Playback(this.action, {this.value});
  final PlaybackAction action;

  /// Seconds, for seeks.
  final double? value;
  @override
  String get type => 'playback';
  @override
  Json toJson() => {'type': type, 'action': action.wire, 'value': value};
}

class SetVolume extends Message {
  const SetVolume(this.level);
  final int level;
  @override
  String get type => 'set_volume';
  @override
  Json toJson() => {'type': type, 'level': level};
}

class SetMute extends Message {
  const SetMute(this.muted);
  final bool muted;
  @override
  String get type => 'set_mute';
  @override
  Json toJson() => {'type': type, 'muted': muted};
}

class SetAudioPreset extends Message {
  const SetAudioPreset(this.preset);
  final AudioPreset preset;
  @override
  String get type => 'set_audio_preset';
  @override
  Json toJson() => {'type': type, 'preset': preset.wire};
}

class SetAudioTrack extends Message {
  const SetAudioTrack(this.index);
  final int index;
  @override
  String get type => 'set_audio_track';
  @override
  Json toJson() => {'type': type, 'index': index};
}

class SetSubtitleTrack extends Message {
  const SetSubtitleTrack(this.index);

  /// null turns subtitles off.
  final int? index;
  @override
  String get type => 'set_subtitle_track';
  @override
  Json toJson() => {'type': type, 'index': index};
}

class Browse extends Message {
  const Browse({
    required this.requestId,
    required this.path,
    this.parentId,
    this.start,
    this.limit,
    this.search,
    this.sort,
    this.descending,
    this.filter,
    this.letters,
  });
  final String requestId;
  final BrowsePath path;
  final String? parentId;
  final int? start;
  final int? limit;
  final String? search;

  /// A library's order: `name` (default), `added`, `year`, `release`, `rating`, …
  final String? sort;

  /// Reverses the sort's usual order.
  final bool? descending;

  /// `unwatched`, `watched`, `resumable` or `favourites`.
  final String? filter;

  /// Ask for where each letter starts (name sort only).
  final bool? letters;

  factory Browse.fromJson(Json j) => Browse(
    requestId: _req<String>(j, 'request_id'),
    path: BrowsePath.fromWire(_req<String>(j, 'path')),
    parentId: j['parent_id'] as String?,
    start: _optInt(j, 'start'),
    limit: _optInt(j, 'limit'),
    search: j['search'] as String?,
    sort: j['sort'] as String?,
    descending: j['descending'] as bool?,
    filter: j['filter'] as String?,
    letters: j['letters'] as bool?,
  );

  Browse withRequestId(String id) => Browse(
    requestId: id,
    path: path,
    parentId: parentId,
    start: start,
    limit: limit,
    search: search,
    sort: sort,
    descending: descending,
    filter: filter,
    letters: letters,
  );

  @override
  String get type => 'browse';
  @override
  Json toJson() => {
    'type': type,
    'request_id': requestId,
    'path': path.wire,
    'parent_id': parentId,
    'start': start,
    'limit': limit,
    'search': search,
    'sort': ?sort,
    'descending': ?descending,
    'filter': ?filter,
    'letters': ?letters,
  };
}

/// Asks for an item's cast, crew and links; answered by [DetailsResult].
/// With [played] or [favorite] the desktop marks the item that way first.
class DetailsRequest extends Message {
  const DetailsRequest({
    required this.requestId,
    required this.itemId,
    this.played,
    this.favorite,
  });
  final String requestId;
  final String itemId;
  final bool? played;
  final bool? favorite;
  @override
  String get type => 'details';
  @override
  Json toJson() => {
    'type': type,
    'request_id': requestId,
    'item_id': itemId,
    'played': ?played,
    'favorite': ?favorite,
  };
}

/// Asks for a page of the desktop's settings; answered by [SettingsResult].
class SettingsRequest extends Message {
  const SettingsRequest({required this.requestId, this.page});
  final String requestId;
  final String? page;
  @override
  String get type => 'settings';
  @override
  Json toJson() => {'type': type, 'request_id': requestId, 'page': page};
}

/// Changes one setting; answered by the page as it is after.
class SettingsChange extends Message {
  const SettingsChange({
    required this.requestId,
    required this.page,
    required this.id,
    this.value,
  });
  final String requestId;
  final String page;
  final String id;
  final String? value;
  @override
  String get type => 'settings_change';
  @override
  Json toJson() => {
    'type': type,
    'request_id': requestId,
    'page': page,
    'id': id,
    'value': value,
  };
}

/// Asks for the technical details of what's playing; answered by
/// [PlaybackInfoResult].
class PlaybackInfoRequest extends Message {
  const PlaybackInfoRequest({required this.requestId});
  final String requestId;
  @override
  String get type => 'playback_info';
  @override
  Json toJson() => {'type': type, 'request_id': requestId};
}

/// Asks for the Custom sound's controls and the meters; answered by
/// [SoundResult].
class SoundRequest extends Message {
  const SoundRequest({required this.requestId});
  final String requestId;
  @override
  String get type => 'sound';
  @override
  Json toJson() => {'type': type, 'request_id': requestId};
}

/// Changes the Custom sound: a profile [action] (`new`, `rename`, `delete`,
/// `bind`, `unbind`; [name] for new and rename), a switch to [profile], [reset]
/// (a section, or `all`), then [values] (control id → value). [bypass] turns
/// A/B (the original sound) on or off.
class SetSound extends Message {
  const SetSound({
    required this.requestId,
    this.values = const {},
    this.reset,
    this.profile,
    this.action,
    this.name,
    this.bypass,
  });
  final String requestId;
  final Map<String, double> values;
  final String? reset;
  final String? profile;
  final String? action;
  final String? name;
  final bool? bypass;
  @override
  String get type => 'set_sound';
  @override
  Json toJson() => {
    'type': type,
    'request_id': requestId,
    'values': values,
    'reset': reset,
    'profile': profile,
    'action': action,
    'name': name,
    'bypass': bypass,
  };
}

/// A new profile picture for the account signed in on the desktop; answered by
/// [ProfileImageResult] or an error.
class SetProfileImage extends Message {
  const SetProfileImage({
    required this.requestId,
    required this.data,
    required this.contentType,
  });
  final String requestId;

  /// The picture, base64-encoded.
  final String data;
  final String contentType;
  @override
  String get type => 'set_profile_image';
  @override
  Json toJson() => {
    'type': type,
    'request_id': requestId,
    'data': data,
    'content_type': contentType,
  };
}

class PlayItem extends Message {
  const PlayItem({required this.itemId, required this.resume});
  final String itemId;
  final bool resume;
  @override
  String get type => 'play_item';
  @override
  Json toJson() => {'type': type, 'item_id': itemId, 'resume': resume};
}

class GetState extends Message {
  const GetState();
  @override
  String get type => 'get_state';
  @override
  Json toJson() => {'type': type};
}

// ----- desktop -> remote

class Welcome extends Message {
  const Welcome({
    required this.proto,
    required this.name,
    required this.paired,
  });
  final int proto;
  final String name;
  final bool paired;
  @override
  String get type => 'welcome';
  @override
  Json toJson() => {
    'type': type,
    'proto': proto,
    'name': name,
    'paired': paired,
  };
}

class PairPrompt extends Message {
  const PairPrompt();
  @override
  String get type => 'pair_prompt';
  @override
  Json toJson() => {'type': type};
}

class Paired extends Message {
  const Paired(this.token);
  final String token;
  @override
  String get type => 'paired';
  @override
  Json toJson() => {'type': type, 'token': token};
}

/// The `state` message.
class DesktopState extends Message {
  const DesktopState({required this.screen, this.nowPlaying, this.textField});

  /// One of [Screens]; kept as a string so new screens don't break the remote.
  final String screen;
  final NowPlaying? nowPlaying;

  /// The text field in use on the desktop, if any (older desktops leave it out).
  final TextFieldState? textField;

  factory DesktopState.fromJson(Json j) {
    final np = j['now_playing'];
    final tf = j['text_field'];
    return DesktopState(
      screen: _req<String>(j, 'screen'),
      nowPlaying: np == null ? null : NowPlaying.fromJson(np as Json),
      textField: tf == null ? null : TextFieldState.fromJson(tf as Json),
    );
  }

  @override
  String get type => 'state';
  @override
  Json toJson() => {
    'type': type,
    'screen': screen,
    'now_playing': nowPlaying?.toJson(),
    'text_field': textField?.toJson(),
  };
}

class BrowseResult extends Message {
  const BrowseResult({
    required this.requestId,
    this.rows,
    this.items,
    this.total,
    this.letters,
  });
  final String requestId;
  final List<BrowseRow>? rows;
  final List<MediaItem>? items;
  final int? total;

  /// Where each letter's titles start (`#`, `A`…`Z`), when asked for.
  final Map<String, int>? letters;

  factory BrowseResult.fromJson(Json j) => BrowseResult(
    requestId: _req<String>(j, 'request_id'),
    rows: (j['rows'] as List?)
        ?.map((e) => BrowseRow.fromJson(e as Json))
        .toList(growable: false),
    items: (j['items'] as List?)
        ?.map((e) => MediaItem.fromJson(e as Json))
        .toList(growable: false),
    total: _optInt(j, 'total'),
    letters: (j['letters'] as Map?)?.map(
      (k, v) => MapEntry(k as String, (v as num).toInt()),
    ),
  );

  @override
  String get type => 'browse_result';
  @override
  Json toJson() => {
    'type': type,
    'request_id': requestId,
    'rows': rows?.map((e) => e.toJson()).toList(),
    'items': items?.map((e) => e.toJson()).toList(),
    'total': total,
    'letters': ?letters,
  };
}

class DetailsResult extends Message {
  const DetailsResult({required this.requestId, required this.item});
  final String requestId;
  final ItemDetails item;

  factory DetailsResult.fromJson(Json j) => DetailsResult(
    requestId: _req<String>(j, 'request_id'),
    item: ItemDetails.fromJson(_req<Json>(j, 'item')),
  );

  @override
  String get type => 'details_result';
  @override
  Json toJson() => {
    'type': type,
    'request_id': requestId,
    'item': item.toJson(),
  };
}

class SettingsResult extends Message {
  const SettingsResult({required this.requestId, required this.page});
  final String requestId;
  final SettingsPage page;

  factory SettingsResult.fromJson(Json j) => SettingsResult(
    requestId: _req<String>(j, 'request_id'),
    page: SettingsPage.fromJson(j),
  );

  @override
  String get type => 'settings_result';
  @override
  Json toJson() => {'type': type, 'request_id': requestId, ...page.toJson()};
}

class PlaybackInfoResult extends Message {
  const PlaybackInfoResult({required this.requestId, required this.info});
  final String requestId;
  final PlaybackInfo info;

  factory PlaybackInfoResult.fromJson(Json j) => PlaybackInfoResult(
    requestId: _req<String>(j, 'request_id'),
    info: PlaybackInfo.fromJson(j),
  );

  @override
  String get type => 'playback_info_result';
  @override
  Json toJson() => {'type': type, 'request_id': requestId, ...info.toJson()};
}

class SoundResult extends Message {
  const SoundResult({required this.requestId, required this.sound});
  final String requestId;
  final SoundPage sound;

  factory SoundResult.fromJson(Json j) => SoundResult(
    requestId: _req<String>(j, 'request_id'),
    sound: SoundPage.fromJson(j),
  );

  @override
  String get type => 'sound_result';
  @override
  Json toJson() => {'type': type, 'request_id': requestId, ...sound.toJson()};
}

/// The Custom sound's controls, and the loudness meters while playing.
class SoundPage {
  const SoundPage({
    required this.preset,
    required this.playing,
    required this.controls,
    this.meter,
    this.profile = '',
    this.profiles = const [],
    this.output,
    this.bound = false,
    this.bypass = false,
  });
  final AudioPreset preset;
  final bool playing;
  final List<SoundControl> controls;
  final SoundMeter? meter;

  /// The active profile, and every saved one.
  final String profile;
  final List<String> profiles;

  /// The output in use, when the TV knows it.
  final String? output;

  /// The active profile is the one for [output].
  final bool bound;

  /// A/B: the original sound is playing.
  final bool bypass;

  SoundControl? control(String id) {
    for (final c in controls) {
      if (c.id == id) return c;
    }
    return null;
  }

  factory SoundPage.fromJson(Json j) => SoundPage(
    preset: AudioPreset.fromWire(j['preset'] as String?),
    playing: _req<bool>(j, 'playing'),
    controls: _req<List>(j, 'controls')
        .map((c) => SoundControl.fromJson((c as Map).cast<String, dynamic>()))
        .toList(growable: false),
    meter: j['meter'] == null
        ? null
        : SoundMeter.fromJson((j['meter'] as Map).cast<String, dynamic>()),
    profile: (j['profile'] as String?) ?? '',
    profiles: ((j['profiles'] as List?) ?? const [])
        .map((e) => e as String)
        .toList(growable: false),
    output: j['output'] as String?,
    bound: (j['bound'] as bool?) ?? false,
    bypass: (j['bypass'] as bool?) ?? false,
  );

  Json toJson() => {
    'preset': preset.wire,
    'playing': playing,
    'controls': controls.map((c) => c.toJson()).toList(),
    'meter': meter?.toJson(),
    'profile': profile,
    'profiles': profiles,
    'output': output,
    'bound': bound,
    'bypass': bypass,
  };
}

enum SoundControlKind {
  slider,
  toggle,
  choice;

  /// Unknown kinds (a newer desktop) read as sliders.
  static SoundControlKind fromWire(String? s) => SoundControlKind.values
      .firstWhere((e) => e.name == s, orElse: () => SoundControlKind.slider);
}

/// One Custom sound setting.
class SoundControl {
  const SoundControl({
    required this.id,
    required this.section,
    required this.label,
    this.hint = '',
    required this.kind,
    required this.min,
    required this.max,
    required this.step,
    this.unit = '',
    this.log = false,
    required this.value,
    required this.display,
    this.options = const [],
    required this.active,
  });
  final String id;
  final String section;
  final String label;
  final String hint;
  final SoundControlKind kind;
  final double min;
  final double max;
  final double step;
  final String unit;
  final bool log;
  final double value;
  final String display;
  final List<String> options;
  final bool active;

  factory SoundControl.fromJson(Json j) => SoundControl(
    id: _req<String>(j, 'id'),
    section: _req<String>(j, 'section'),
    label: _req<String>(j, 'label'),
    hint: (j['hint'] as String?) ?? '',
    kind: SoundControlKind.fromWire(j['kind'] as String?),
    min: _reqNum(j, 'min'),
    max: _reqNum(j, 'max'),
    step: _reqNum(j, 'step'),
    unit: (j['unit'] as String?) ?? '',
    log: (j['log'] as bool?) ?? false,
    value: _reqNum(j, 'value'),
    display: _req<String>(j, 'display'),
    options: ((j['options'] as List?) ?? const [])
        .map((e) => e as String)
        .toList(growable: false),
    active: _req<bool>(j, 'active'),
  );

  Json toJson() => {
    'id': id,
    'section': section,
    'label': label,
    'hint': hint,
    'kind': kind.name,
    'min': min,
    'max': max,
    'step': step,
    'unit': unit,
    'log': log,
    'value': value,
    'display': display,
    'options': options,
    'active': active,
  };
}

/// Loudness in LUFS before and after processing (momentary 400 ms, short-term
/// 3 s), the ranges once measured, and the gains the TV applies.
class SoundMeter {
  const SoundMeter({
    required this.inMomentary,
    required this.outMomentary,
    required this.inShort,
    required this.outShort,
    this.rangeIn,
    this.rangeOut,
    required this.levelDb,
    required this.matchDb,
    this.note = '',
  });
  final double inMomentary;
  final double outMomentary;
  final double inShort;
  final double outShort;
  final double? rangeIn;
  final double? rangeOut;
  final double levelDb;
  final double matchDb;
  final String note;

  factory SoundMeter.fromJson(Json j) => SoundMeter(
    inMomentary: _reqNum(j, 'in_momentary'),
    outMomentary: _reqNum(j, 'out_momentary'),
    inShort: _reqNum(j, 'in_short'),
    outShort: _reqNum(j, 'out_short'),
    rangeIn: _optNum(j, 'range_in'),
    rangeOut: _optNum(j, 'range_out'),
    levelDb: _reqNum(j, 'level_db'),
    matchDb: _reqNum(j, 'match_db'),
    note: (j['note'] as String?) ?? '',
  );

  Json toJson() => {
    'in_momentary': inMomentary,
    'out_momentary': outMomentary,
    'in_short': inShort,
    'out_short': outShort,
    'range_in': rangeIn,
    'range_out': rangeOut,
    'level_db': levelDb,
    'match_db': matchDb,
    'note': note,
  };
}

/// Technical details of what's playing, section by section.
class PlaybackInfo {
  const PlaybackInfo({
    required this.playing,
    required this.sections,
    this.title = '',
  });
  final bool playing;
  final String title;
  final List<InfoSection> sections;

  factory PlaybackInfo.fromJson(Json j) => PlaybackInfo(
    playing: _req<bool>(j, 'playing'),
    title: (j['title'] as String?) ?? '',
    sections: _req<List>(j, 'sections')
        .map((s) => InfoSection.fromJson((s as Map).cast<String, dynamic>()))
        .toList(),
  );

  Json toJson() => {
    'playing': playing,
    if (title.isNotEmpty) 'title': title,
    'sections': sections.map((s) => s.toJson()).toList(),
  };
}

class InfoSection {
  const InfoSection({required this.title, required this.rows});
  final String title;

  /// (label, value) pairs.
  final List<(String, String)> rows;

  factory InfoSection.fromJson(Json j) => InfoSection(
    title: _req<String>(j, 'title'),
    rows: _req<List>(j, 'rows').map((r) {
      final m = (r as Map).cast<String, dynamic>();
      return (_req<String>(m, 'label'), _req<String>(m, 'value'));
    }).toList(),
  );

  Json toJson() => {
    'title': title,
    'rows': [
      for (final (l, v) in rows) {'label': l, 'value': v},
    ],
  };
}

class ProfileImageResult extends Message {
  const ProfileImageResult({required this.requestId, required this.message});
  final String requestId;
  final String message;
  @override
  String get type => 'profile_image_result';
  @override
  Json toJson() => {'type': type, 'request_id': requestId, 'message': message};
}

/// A page of the desktop's settings.
class SettingsPage {
  const SettingsPage({
    required this.id,
    required this.title,
    required this.rows,
    this.parent,
  });
  final String id;
  final String title;
  final String? parent;
  final List<SettingRow> rows;

  factory SettingsPage.fromJson(Json j) => SettingsPage(
    id: _req<String>(j, 'id'),
    title: _req<String>(j, 'title'),
    parent: j['parent'] as String?,
    rows: _req<List>(
      j,
      'rows',
    ).map((e) => SettingRow.fromJson(e as Json)).toList(growable: false),
  );

  Json toJson() => {
    'id': id,
    'title': title,
    'parent': parent,
    'rows': rows.map((r) => r.toJson()).toList(),
  };
}

enum SettingKind {
  link,
  toggle,
  choice,
  action,
  stepper,
  unknown;

  static SettingKind fromWire(String s) =>
      values.firstWhere((k) => k.name == s, orElse: () => unknown);
}

class SettingOption {
  const SettingOption({required this.key, required this.label});
  final String key;
  final String label;
  factory SettingOption.fromJson(Json j) => SettingOption(
    key: _req<String>(j, 'key'),
    label: _req<String>(j, 'label'),
  );
  Json toJson() => {'key': key, 'label': label};
}

class SettingRow {
  const SettingRow({
    required this.id,
    required this.kind,
    required this.label,
    this.hint = '',
    this.section = '',
    this.value = '',
    this.on,
    this.options = const [],
    this.current,
    this.page,
  });
  final String id;
  final SettingKind kind;
  final String label;
  final String hint;

  /// Heading of the group this row starts.
  final String section;
  final String value;
  final bool? on;
  final List<SettingOption> options;
  final String? current;
  final String? page;

  factory SettingRow.fromJson(Json j) => SettingRow(
    id: _req<String>(j, 'id'),
    kind: SettingKind.fromWire(_req<String>(j, 'kind')),
    label: _req<String>(j, 'label'),
    hint: (j['hint'] as String?) ?? '',
    section: (j['section'] as String?) ?? '',
    value: (j['value'] as String?) ?? '',
    on: j['on'] as bool?,
    options: ((j['options'] as List?) ?? const [])
        .map((e) => SettingOption.fromJson(e as Json))
        .toList(growable: false),
    current: j['current'] as String?,
    page: j['page'] as String?,
  );

  Json toJson() => {
    'id': id,
    'kind': kind.name,
    'label': label,
    if (hint.isNotEmpty) 'hint': hint,
    if (section.isNotEmpty) 'section': section,
    if (value.isNotEmpty) 'value': value,
    'on': on,
    if (options.isNotEmpty) 'options': options.map((o) => o.toJson()).toList(),
    'current': current,
    'page': page,
  };
}

/// About an item: for an episode, [people] starts with the show's cast and [links] ends
/// with the show's pages.
class ItemDetails {
  const ItemDetails({
    required this.id,
    required this.name,
    required this.type,
    this.overview,
    this.year,
    this.premiereDate,
    this.officialRating,
    this.communityRating,
    this.genres = const [],
    this.people = const [],
    this.links = const [],
    this.tagline,
    this.runtimeSeconds,
    this.played,
    this.favorite,
    this.resumeSeconds,
    this.progress,
    this.nextUp,
    this.seriesId,
    this.seriesName,
    this.seasonId,
    this.index,
    this.parentIndex,
    this.logoId,
    this.backdropId,
  });
  final String id;
  final String name;
  final String type;
  final String? tagline;
  final double? runtimeSeconds;
  final bool? played;
  final bool? favorite;

  /// Where playback resumes, for a partly watched film or episode.
  final double? resumeSeconds;
  final double? progress;

  /// For a show: the episode Play starts.
  final MediaItem? nextUp;
  final String? seriesId;
  final String? seriesName;
  final String? seasonId;

  /// Episode number, and its season's.
  final int? index;
  final int? parentIndex;

  /// Whose Logo / Backdrop picture to show (an episode's are usually its show's).
  final String? logoId;
  final String? backdropId;
  final String? overview;
  final int? year;
  final String? premiereDate;
  final String? officialRating;
  final double? communityRating;
  final List<String> genres;
  final List<Person> people;
  final List<ExternalLink> links;

  /// The item's own actors and guest stars, in billing order.
  List<Person> get cast =>
      people.where((p) => p.isCast && !p.showCast).toList();

  /// On an episode: the show's regular cast.
  List<Person> get showCast => people.where((p) => p.showCast).toList();

  /// Directors, writers and the rest of the crew.
  List<Person> get crew =>
      people.where((p) => !p.isCast && !p.showCast).toList();

  factory ItemDetails.fromJson(Json j) => ItemDetails(
    id: _req<String>(j, 'id'),
    name: _req<String>(j, 'name'),
    type: _req<String>(j, 'type'),
    overview: j['overview'] as String?,
    year: _optInt(j, 'year'),
    premiereDate: j['premiere_date'] as String?,
    officialRating: j['official_rating'] as String?,
    communityRating: _optNum(j, 'community_rating'),
    genres: ((j['genres'] as List?) ?? const []).cast<String>().toList(
      growable: false,
    ),
    people: ((j['people'] as List?) ?? const [])
        .map((e) => Person.fromJson(e as Json))
        .toList(growable: false),
    links: ((j['links'] as List?) ?? const [])
        .map((e) => ExternalLink.fromJson(e as Json))
        .toList(growable: false),
    tagline: j['tagline'] as String?,
    runtimeSeconds: _optNum(j, 'runtime_seconds'),
    played: j['played'] as bool?,
    favorite: j['favorite'] as bool?,
    resumeSeconds: _optNum(j, 'resume_seconds'),
    progress: _optNum(j, 'progress'),
    nextUp: j['next_up'] == null
        ? null
        : MediaItem.fromJson(j['next_up'] as Json),
    seriesId: j['series_id'] as String?,
    seriesName: j['series_name'] as String?,
    seasonId: j['season_id'] as String?,
    index: _optInt(j, 'index'),
    parentIndex: _optInt(j, 'parent_index'),
    logoId: j['logo_id'] as String?,
    backdropId: j['backdrop_id'] as String?,
  );

  Json toJson() => {
    'id': id,
    'name': name,
    'type': type,
    'overview': overview,
    'year': year,
    'premiere_date': premiereDate,
    'official_rating': officialRating,
    'community_rating': communityRating,
    'genres': genres,
    'people': people.map((p) => p.toJson()).toList(),
    'links': links.map((l) => l.toJson()).toList(),
    'tagline': tagline,
    'runtime_seconds': runtimeSeconds,
    'played': played,
    'favorite': favorite,
    'resume_seconds': resumeSeconds,
    'progress': progress,
    'next_up': nextUp?.toJson(),
    'series_id': seriesId,
    'series_name': seriesName,
    'season_id': seasonId,
    'index': index,
    'parent_index': parentIndex,
    'logo_id': logoId,
    'backdrop_id': backdropId,
  };
}

class Person {
  const Person({
    required this.id,
    required this.name,
    required this.kind,
    required this.hasImage,
    this.role,
    this.showCast = false,
  });
  final String id;
  final String name;
  final String? role;

  /// `Actor`, `GuestStar`, `Director`, `Writer`, ...
  final String kind;
  final bool hasImage;

  /// One of the show's regular cast, on an episode that doesn't list them itself.
  final bool showCast;

  bool get isCast => kind == 'Actor' || kind == 'GuestStar';

  factory Person.fromJson(Json j) => Person(
    id: _req<String>(j, 'id'),
    name: _req<String>(j, 'name'),
    role: j['role'] as String?,
    kind: _req<String>(j, 'kind'),
    hasImage: _req<bool>(j, 'has_image'),
    showCast: (j['show_cast'] as bool?) ?? false,
  );

  Json toJson() => {
    'id': id,
    'name': name,
    'role': role,
    'kind': kind,
    'has_image': hasImage,
    if (showCast) 'show_cast': true,
  };
}

class ExternalLink {
  const ExternalLink({required this.name, required this.url});
  final String name;
  final String url;

  factory ExternalLink.fromJson(Json j) =>
      ExternalLink(name: _req<String>(j, 'name'), url: _req<String>(j, 'url'));

  Json toJson() => {'name': name, 'url': url};
}

/// The `error` message.
class ErrorMessage extends Message {
  const ErrorMessage({
    required this.code,
    required this.message,
    this.requestId,
  });

  /// One of [ErrorCodes].
  final String code;
  final String message;
  final String? requestId;
  @override
  String get type => 'error';
  @override
  Json toJson() => {
    'type': type,
    'code': code,
    'message': message,
    'request_id': requestId,
  };
}

class Pong extends Message {
  const Pong();
  @override
  String get type => 'pong';
  @override
  Json toJson() => {'type': type};
}

/// A message with a `type` this remote doesn't know (from a newer desktop).
class UnknownMessage extends Message {
  const UnknownMessage(this.type, this.raw);
  @override
  final String type;
  final Json raw;
  @override
  Json toJson() => raw;
}
