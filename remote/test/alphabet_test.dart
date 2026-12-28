import 'package:flutter_test/flutter_test.dart';
import 'package:luminance_remote/ui/alphabet_scroller.dart';

void main() {
  test('letter starts come from the desktop\'s letters', () {
    final s = letterStarts({'#': 0, 'A': 2, 'C': 5});
    expect(s.length, alphabet.length);
    expect(s[alphabet.indexOf('#')], 0);
    expect(s[alphabet.indexOf('A')], 2);
    expect(s[alphabet.indexOf('B')], -1);
    expect(s[alphabet.indexOf('C')], 5);
    expect(s[alphabet.indexOf('Z')], -1);
  });

  test('picks the nearest letter with something under it', () {
    final s = letterStarts({'A': 0, 'M': 40});
    expect(nearestLetter(s, alphabet.indexOf('C')), alphabet.indexOf('A'));
    expect(nearestLetter(s, alphabet.indexOf('Z')), alphabet.indexOf('M'));
    expect(nearestLetter(letterStarts({}), 5), -1);
  });

  test('finds the letter an item is filed under', () {
    final s = letterStarts({'#': 0, 'A': 2, 'M': 40});
    expect(letterOfIndex(s, 0), alphabet.indexOf('#'));
    expect(letterOfIndex(s, 1), alphabet.indexOf('#'));
    expect(letterOfIndex(s, 2), alphabet.indexOf('A'));
    expect(letterOfIndex(s, 39), alphabet.indexOf('A'));
    expect(letterOfIndex(s, 500), alphabet.indexOf('M'));
    expect(letterOfIndex(letterStarts({'B': 3}), 0), -1);
  });

  test('only long lists with letters spread out get the scroller', () {
    final s = letterStarts({'A': 0, 'B': 20});
    expect(AlphabetScroller.worthShowing(s, 40), isTrue);
    expect(AlphabetScroller.worthShowing(s, 29), isFalse);
    expect(AlphabetScroller.worthShowing(letterStarts({'A': 0}), 40), isFalse);
    expect(AlphabetScroller.worthShowing(null, 40), isFalse);
  });
}
