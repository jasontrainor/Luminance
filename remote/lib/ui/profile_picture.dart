import 'dart:convert';

import 'package:image_picker/image_picker.dart';
import 'package:material_ui/material_ui.dart';

import 'app_scope.dart';

/// Picks a photo on the phone and sends it to the TV as the profile picture of
/// the Jellyfin account signed in there.
Future<void> sendProfilePicture(BuildContext context) async {
  final client = context.client;
  final messenger = ScaffoldMessenger.maybeOf(context);
  void say(String text) =>
      messenger?.showSnackBar(SnackBar(content: Text(text)));
  final XFile? file;
  try {
    // Scaled down on the phone: the desktop accepts up to 1.5 MB.
    file = await ImagePicker().pickImage(
      source: ImageSource.gallery,
      maxWidth: 800,
      maxHeight: 800,
      imageQuality: 85,
    );
  } catch (e) {
    say('Couldn\'t open your photos');
    return;
  }
  if (file == null) return;
  final bytes = await file.readAsBytes();
  final name = file.name.toLowerCase();
  final type = name.endsWith('.png')
      ? 'image/png'
      : name.endsWith('.webp')
      ? 'image/webp'
      : 'image/jpeg';
  if (bytes.length > 1500000) {
    say('That picture is too big');
    return;
  }
  say('Sending the picture…');
  try {
    final message = await client.setProfileImage(base64Encode(bytes), type);
    say(message);
  } catch (e) {
    say('$e');
  }
}
