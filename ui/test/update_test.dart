import 'package:flutter_test/flutter_test.dart';
import 'package:warpath_helper_ui/update.dart';

void main() {
  test('newerUpdate prefers the higher version', () {
    final older = AppUpdate(
      version: '1.2.1',
      notes: '',
      sha256: '',
      size: 0,
      downloadUrl: 'http://example/old.exe',
    );
    final newer = AppUpdate(
      version: '1.2.2',
      notes: '',
      sha256: '',
      size: 0,
      downloadUrl: 'http://example/new.exe',
    );
    expect(compareVersions('1.2.2', '1.2.1'), greaterThan(0));
    expect(newerUpdate(older, newer)?.version, '1.2.2');
    expect(newerUpdate(newer, older)?.version, '1.2.2');
    expect(newerUpdate(null, older)?.version, '1.2.1');
  });

  test('preferred update source is relay.2000gallery.art', () {
    expect(preferredUpdateUrl, 'https://relay.2000gallery.art/warpath');
    expect(localUpdateSources().first, preferredUpdateUrl);
  });
}
