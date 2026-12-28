import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../protocol/messages.dart';
import 'app_scope.dart';
import 'theme.dart';

/// Opens a page of the desktop's settings (`top`, `audio`, ..., or `player`).
Future<void> openTvSettings(BuildContext context, [String page = 'top']) =>
    Navigator.of(context).push(
      MaterialPageRoute<void>(builder: (_) => TvSettingsScreen(page: page)),
    );

/// One page of the desktop's settings, as its Settings screen has it. Every change goes to
/// the desktop, which answers with the page as it is after.
class TvSettingsScreen extends StatefulWidget {
  const TvSettingsScreen({super.key, required this.page});
  final String page;

  @override
  State<TvSettingsScreen> createState() => _TvSettingsScreenState();
}

class _TvSettingsScreenState extends State<TvSettingsScreen> {
  SettingsPage? _page;
  Object? _error;
  bool _busy = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_page == null && _error == null) _load();
  }

  Future<void> _load() async {
    try {
      final p = await context.client.settings(widget.page);
      if (mounted) {
        setState(() {
          _page = p;
          _error = null;
        });
      }
    } catch (e) {
      if (mounted) setState(() => _error = e);
    }
  }

  Future<void> _change(SettingRow row, [String? value]) async {
    if (_busy) return;
    HapticFeedback.selectionClick();
    setState(() => _busy = true);
    try {
      final p = await context.client.changeSetting(widget.page, row.id, value);
      if (mounted) setState(() => _page = p);
    } catch (e) {
      if (mounted) {
        ScaffoldMessenger.maybeOf(context)?.showSnackBar(
          SnackBar(content: Text('Couldn\'t change ${row.label}')),
        );
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _pick(SettingRow row) async {
    final key = await showModalBottomSheet<String>(
      context: context,
      isScrollControlled: true,
      useSafeArea: true,
      builder: (context) => _ChoiceSheet(row: row),
    );
    if (key != null && key != row.current) await _change(row, key);
  }

  @override
  Widget build(BuildContext context) {
    final page = _page;
    return Scaffold(
      appBar: AppBar(
        title: Text(page?.title ?? 'TV settings'),
        bottom: _busy
            ? const PreferredSize(
                preferredSize: Size.fromHeight(2),
                child: LinearProgressIndicator(minHeight: 2),
              )
            : null,
      ),
      body: page == null
          ? Center(
              child: _error == null
                  ? const CircularProgressIndicator()
                  : Column(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        Text(
                          widget.page == 'player'
                              ? 'Nothing is playing on the TV'
                              : 'Couldn\'t load the TV\'s settings',
                          style: const TextStyle(color: Palette.textDim),
                        ),
                        const SizedBox(height: 12),
                        TextButton(
                          onPressed: () {
                            setState(() => _error = null);
                            _load();
                          },
                          child: const Text('Try again'),
                        ),
                      ],
                    ),
            )
          : RefreshIndicator(
              onRefresh: _load,
              child: ListView(
                padding: EdgeInsets.only(
                  bottom: 32 + MediaQuery.viewPaddingOf(context).bottom,
                ),
                children: [
                  for (final row in page.rows) ...[
                    if (row.section.isNotEmpty) _Section(row.section),
                    _row(context, row),
                  ],
                ],
              ),
            ),
    );
  }

  Widget _row(BuildContext context, SettingRow row) {
    final hint = row.hint.isEmpty ? null : Text(row.hint);
    switch (row.kind) {
      case SettingKind.toggle:
        return SwitchListTile(
          title: Text(row.label),
          subtitle: hint,
          value: row.on ?? false,
          onChanged: (v) => _change(row, v ? 'true' : 'false'),
        );
      case SettingKind.choice:
        return ListTile(
          title: Text(row.label),
          subtitle: hint,
          trailing: _Value(row.value),
          onTap: () => _pick(row),
        );
      case SettingKind.stepper:
        return ListTile(
          title: Text(row.label),
          subtitle: hint,
          trailing: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              IconButton.filledTonal(
                tooltip: 'Less',
                onPressed: () => _change(row, '-1'),
                icon: const Icon(Icons.remove_rounded),
              ),
              SizedBox(
                width: 92,
                child: Text(
                  row.value,
                  textAlign: TextAlign.center,
                  maxLines: 2,
                  style: const TextStyle(
                    fontWeight: FontWeight.w600,
                    fontFeatures: [FontFeature.tabularFigures()],
                  ),
                ),
              ),
              IconButton.filledTonal(
                tooltip: 'More',
                onPressed: () => _change(row, '+1'),
                icon: const Icon(Icons.add_rounded),
              ),
            ],
          ),
        );
      case SettingKind.link:
        return ListTile(
          title: Text(row.label),
          subtitle: hint,
          trailing: const Icon(Icons.chevron_right_rounded),
          onTap: row.page == null
              ? null
              : () => openTvSettings(context, row.page!).then((_) => _load()),
        );
      case SettingKind.action:
      case SettingKind.unknown:
        return ListTile(
          title: Text(row.label),
          subtitle: hint,
          trailing: row.value.isEmpty ? null : _Value(row.value),
          onTap: () => _change(row),
        );
    }
  }
}

class _Section extends StatelessWidget {
  const _Section(this.text);
  final String text;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(16, 22, 16, 4),
    child: Text(
      text.toUpperCase(),
      style: Theme.of(context).textTheme.labelMedium
          ?.copyWith(color: Palette.textDim, letterSpacing: 1.4),
    ),
  );
}

class _Value extends StatelessWidget {
  const _Value(this.text);
  final String text;

  @override
  Widget build(BuildContext context) => ConstrainedBox(
    constraints: const BoxConstraints(maxWidth: 150),
    child: Text(
      text,
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      textAlign: TextAlign.end,
      style: const TextStyle(color: Palette.textDim),
    ),
  );
}

/// The options of a choice; pops with the picked key.
class _ChoiceSheet extends StatelessWidget {
  const _ChoiceSheet({required this.row});
  final SettingRow row;

  @override
  Widget build(BuildContext context) => DraggableScrollableSheet(
    expand: false,
    initialChildSize: row.options.length > 8 ? 0.7 : 0.45,
    maxChildSize: 0.92,
    builder: (context, scroll) => ListView(
      controller: scroll,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(20, 18, 20, 8),
          child: Text(
            row.label,
            style: Theme.of(context).textTheme.titleMedium
                ?.copyWith(fontWeight: FontWeight.w700),
          ),
        ),
        for (final o in row.options)
          ListTile(
            title: Text(o.label),
            trailing: o.key == row.current
                ? const Icon(Icons.check_rounded, color: Palette.accent)
                : null,
            onTap: () => Navigator.pop(context, o.key),
          ),
      ],
    ),
  );
}
