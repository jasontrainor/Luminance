import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../platform.dart';
import '../protocol/messages.dart';
import 'app_scope.dart';
import 'theme.dart';
import 'widgets.dart';

/// "About this episode" on the Now Playing sheet: the story, cast photos, crew and links to
/// IMDb and the like. Asked of the desktop once per item.
class DetailsSection extends StatefulWidget {
  const DetailsSection({super.key, required this.itemId});
  final String itemId;

  @override
  State<DetailsSection> createState() => _DetailsSectionState();
}

class _DetailsSectionState extends State<DetailsSection> {
  Future<ItemDetails>? _future;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _future ??= context.client.details(widget.itemId);
  }

  @override
  void didUpdateWidget(DetailsSection old) {
    super.didUpdateWidget(old);
    if (old.itemId != widget.itemId) {
      _future = context.client.details(widget.itemId);
    }
  }

  @override
  Widget build(BuildContext context) {
    return FutureBuilder<ItemDetails>(
      future: _future,
      builder: (context, snap) {
        if (snap.hasError) {
          return Padding(
            padding: const EdgeInsets.only(top: 18),
            child: Row(
              children: [
                const Expanded(
                  child: Text(
                    'Couldn\'t load the details',
                    style: TextStyle(color: Palette.textDim),
                  ),
                ),
                TextButton(
                  onPressed: () => setState(
                    () => _future = context.client.details(widget.itemId),
                  ),
                  child: const Text('Try again'),
                ),
              ],
            ),
          );
        }
        final d = snap.data;
        if (d == null) {
          return const Padding(
            padding: EdgeInsets.symmetric(vertical: 28),
            child: Center(
              child: SizedBox(
                width: 22,
                height: 22,
                child: CircularProgressIndicator(strokeWidth: 2),
              ),
            ),
          );
        }
        return _Details(d: d);
      },
    );
  }
}

class _Details extends StatelessWidget {
  const _Details({required this.d});
  final ItemDetails d;

  @override
  Widget build(BuildContext context) {
    final cast = d.cast;
    final crew = d.crew;
    final meta = [
      if (d.premiereDate != null)
        _date(d.premiereDate!)
      else if (d.year != null)
        '${d.year}',
      if (d.officialRating != null) d.officialRating!,
      if (d.communityRating != null)
        _star + d.communityRating!.toStringAsFixed(1),
      ...d.genres.take(3),
    ];
    final crewLines = <String>[
      for (final role in const ['Director', 'Writer', 'Creator'])
        if (crew.any((p) => p.kind == role))
          '${_crewLabel(role)} ${crew.where((p) => p.kind == role).map((p) => p.name).join(', ')}',
    ];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        const SizedBox(height: 22),
        _Label(
          d.type == 'Episode'
              ? 'About this episode'
              : d.type == 'Movie'
              ? 'About this film'
              : 'About',
        ),
        if (meta.isNotEmpty) ...[
          const SizedBox(height: 8),
          Text.rich(
            TextSpan(
              children: [
                for (final (i, part) in meta.indexed) ...[
                  if (i > 0) const TextSpan(text: '  ·  '),
                  if (part.startsWith(_star)) ...[
                    const WidgetSpan(
                      alignment: PlaceholderAlignment.middle,
                      child: Icon(
                        Icons.star_rounded,
                        size: 15,
                        color: Palette.textDim,
                      ),
                    ),
                    TextSpan(text: ' ${part.substring(_star.length)}'),
                  ] else
                    TextSpan(text: part),
                ],
              ],
            ),
            style: const TextStyle(color: Palette.textDim, fontSize: 13),
          ),
        ],
        if (d.overview != null) ...[
          const SizedBox(height: 10),
          _Overview(text: d.overview!),
        ],
        if (cast.isNotEmpty)
          _CastRow(
            title: d.type == 'Episode' ? 'In this episode' : 'Cast',
            people: cast,
          ),
        for (final line in crewLines) ...[
          const SizedBox(height: 6),
          Text(line, style: const TextStyle(color: Palette.textDim)),
        ],
        if (d.showCast.isNotEmpty)
          _CastRow(title: 'Show cast', people: d.showCast),
        if (d.links.isNotEmpty) ...[
          const SizedBox(height: 16),
          Wrap(
            spacing: 8,
            runSpacing: 8,
            children: [for (final l in d.links) _LinkChip(link: l)],
          ),
        ],
      ],
    );
  }
}

/// Marks the rating in the meta line, where it's drawn with a star icon.
const _star = '\u0000star';

String _crewLabel(String kind) => switch (kind) {
  'Director' => 'Directed by',
  'Writer' => 'Written by',
  _ => 'Created by',
};

/// "2026-03-04" → "4 Mar 2026".
String _date(String iso) {
  final d = DateTime.tryParse(iso);
  if (d == null) return iso;
  const months = [
    'Jan',
    'Feb',
    'Mar',
    'Apr',
    'May',
    'Jun',
    'Jul',
    'Aug',
    'Sep',
    'Oct',
    'Nov',
    'Dec',
  ];
  return '${d.day} ${months[d.month - 1]} ${d.year}';
}

class _Label extends StatelessWidget {
  const _Label(this.text);
  final String text;

  @override
  Widget build(BuildContext context) => Text(
    text.toUpperCase(),
    style: Theme.of(context).textTheme.labelMedium
        ?.copyWith(color: Palette.textDim, letterSpacing: 1.4),
  );
}

/// The story, four lines until tapped.
class _Overview extends StatefulWidget {
  const _Overview({required this.text});
  final String text;

  @override
  State<_Overview> createState() => _OverviewState();
}

class _OverviewState extends State<_Overview> {
  bool _open = false;

  @override
  Widget build(BuildContext context) => GestureDetector(
    onTap: () => setState(() => _open = !_open),
    child: AnimatedSize(
      duration: const Duration(milliseconds: 180),
      alignment: Alignment.topCenter,
      child: Text(
        widget.text,
        maxLines: _open ? null : 4,
        overflow: _open ? TextOverflow.visible : TextOverflow.ellipsis,
        style: const TextStyle(height: 1.4),
      ),
    ),
  );
}

/// A titled, sideways-scrolling row of cast photos.
class _CastRow extends StatelessWidget {
  const _CastRow({required this.title, required this.people});
  final String title;
  final List<Person> people;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      const SizedBox(height: 20),
      _Label(title),
      const SizedBox(height: 10),
      SizedBox(
        height: 148,
        child: ListView.separated(
          scrollDirection: Axis.horizontal,
          itemCount: people.length,
          separatorBuilder: (_, _) => const SizedBox(width: 12),
          itemBuilder: (context, i) => _CastCard(p: people[i]),
        ),
      ),
    ],
  );
}

class _CastCard extends StatelessWidget {
  const _CastCard({required this.p});
  final Person p;

  @override
  Widget build(BuildContext context) {
    final initials = p.name
        .split(' ')
        .where((w) => w.isNotEmpty)
        .take(2)
        .map((w) => w[0])
        .join();
    return SizedBox(
      width: 84,
      child: Column(
        children: [
          SizedBox(
            width: 76,
            height: 76,
            child: p.hasImage
                ? ArtImage(itemId: p.id, width: 76, radius: 38, label: initials)
                : CircleAvatar(
                    backgroundColor: Palette.surfaceHighest,
                    child: Text(
                      initials,
                      style: const TextStyle(
                        fontSize: 22,
                        fontWeight: FontWeight.w700,
                        color: Palette.textDim,
                      ),
                    ),
                  ),
          ),
          const SizedBox(height: 6),
          Text(
            p.name,
            maxLines: 2,
            textAlign: TextAlign.center,
            overflow: TextOverflow.ellipsis,
            style: const TextStyle(fontSize: 12, fontWeight: FontWeight.w600),
          ),
          if (p.role != null)
            Text(
              p.role!,
              maxLines: 1,
              textAlign: TextAlign.center,
              overflow: TextOverflow.ellipsis,
              style: const TextStyle(fontSize: 11, color: Palette.textDim),
            ),
        ],
      ),
    );
  }
}

class _LinkChip extends StatelessWidget {
  const _LinkChip({required this.link});
  final ExternalLink link;

  @override
  Widget build(BuildContext context) => ActionChip(
    avatar: const Icon(Icons.open_in_new_rounded, size: 16),
    label: Text(link.name),
    onPressed: () async {
      HapticFeedback.selectionClick();
      final ok = await PlatformBridge.instance.openUrl(link.url);
      if (!ok && context.mounted) {
        ScaffoldMessenger.maybeOf(
          context,
        )?.showSnackBar(SnackBar(content: Text('Couldn\'t open ${link.name}')));
      }
    },
  );
}
