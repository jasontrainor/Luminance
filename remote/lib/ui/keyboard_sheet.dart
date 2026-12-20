import 'dart:async';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../connection/remote_client.dart';
import '../protocol/messages.dart';
import 'theme.dart';

/// Whether a keyboard sheet is showing, so a second one isn't opened.
bool _sheetOpen = false;

/// Opens the phone's keyboard for the desktop's text field in use (or, with
/// none in use, for whatever field gets focus next).
Future<void> openKeyboard(BuildContext context, RemoteClient client) async {
  if (_sheetOpen) return;
  _sheetOpen = true;
  try {
    await showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      builder: (context) => Padding(
        padding: EdgeInsets.only(
          bottom: MediaQuery.viewInsetsOf(context).bottom + 16,
          left: 20,
          right: 20,
        ),
        child: KeyboardSheet(client: client),
      ),
    );
  } finally {
    _sheetOpen = false;
  }
}

/// Opens the keyboard by itself whenever a text field opens on the desktop
/// (search, sign-in, a playlist's name, a Quick Connect code).
class TypingWatcher extends StatefulWidget {
  const TypingWatcher({super.key, required this.client, required this.child});
  final RemoteClient client;
  final Widget child;

  @override
  State<TypingWatcher> createState() => _TypingWatcherState();
}

class _TypingWatcherState extends State<TypingWatcher> {
  String? _openFor;

  @override
  void initState() {
    super.initState();
    widget.client.state.addListener(_check);
  }

  @override
  void dispose() {
    widget.client.state.removeListener(_check);
    super.dispose();
  }

  void _check() {
    final field = widget.client.state.value?.textField;
    if (field == null) {
      _openFor = null;
      return;
    }
    // Once per field opening, not on every keystroke's echo.
    if (_openFor == field.label) return;
    _openFor = field.label;
    if (mounted && !_sheetOpen) {
      HapticFeedback.selectionClick();
      openKeyboard(context, widget.client);
    }
  }

  @override
  Widget build(BuildContext context) => widget.child;
}

/// Types into the desktop's field as you go; Enter accepts it there too.
class KeyboardSheet extends StatefulWidget {
  const KeyboardSheet({super.key, required this.client});
  final RemoteClient client;

  @override
  State<KeyboardSheet> createState() => _KeyboardSheetState();
}

class _KeyboardSheetState extends State<KeyboardSheet> {
  late final TextFieldState? _field = widget.client.state.value?.textField;
  late final _c = TextEditingController(text: _field?.text ?? '');
  Timer? _debounce;
  bool _closing = false;

  @override
  void initState() {
    super.initState();
    widget.client.state.addListener(_onState);
  }

  @override
  void dispose() {
    widget.client.state.removeListener(_onState);
    _debounce?.cancel();
    _c.dispose();
    super.dispose();
  }

  /// The desktop closed the field (Done there, or Back): close here too.
  void _onState() {
    if (_field != null &&
        widget.client.state.value?.textField == null &&
        !_closing &&
        mounted) {
      _closing = true;
      Navigator.pop(context);
    }
  }

  void _changed(String t) {
    if (_field == null) return; // No field yet: send on Enter only.
    _debounce?.cancel();
    _debounce = Timer(
      const Duration(milliseconds: 150),
      () => widget.client.text(t),
    );
  }

  void _send() {
    _debounce?.cancel();
    final t = _c.text;
    if (_field == null && t.isEmpty) return;
    HapticFeedback.lightImpact();
    _closing = true;
    widget.client.text(t, submit: true);
    Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) {
    final f = _field;
    final secret = f?.secret ?? false;
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          f == null ? 'Type on the TV' : f.label,
          style: const TextStyle(fontSize: 18, fontWeight: FontWeight.w700),
        ),
        const SizedBox(height: 4),
        Text(
          f == null
              ? 'Goes into the focused text field, such as search.'
              : 'Shows on the TV as you type. Enter accepts it.',
          style: const TextStyle(color: Palette.textDim),
        ),
        const SizedBox(height: 14),
        Row(
          children: [
            Expanded(
              child: TextField(
                controller: _c,
                autofocus: true,
                obscureText: secret,
                autocorrect: !secret,
                enableSuggestions: !secret,
                keyboardType: f?.label == 'Server address'
                    ? TextInputType.url
                    : TextInputType.text,
                textInputAction: TextInputAction.send,
                onChanged: _changed,
                onSubmitted: (_) => _send(),
                decoration: InputDecoration(
                  hintText: f?.label ?? 'Search text',
                  prefixIcon: Icon(
                    secret
                        ? Icons.lock_rounded
                        : (f == null || f.label == 'Search')
                        ? Icons.search_rounded
                        : Icons.edit_rounded,
                  ),
                ),
              ),
            ),
            const SizedBox(width: 10),
            IconButton.filled(
              onPressed: _send,
              iconSize: 26,
              padding: const EdgeInsets.all(14),
              icon: const Icon(Icons.send_rounded),
            ),
          ],
        ),
      ],
    );
  }
}
