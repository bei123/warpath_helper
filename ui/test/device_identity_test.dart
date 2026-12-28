import 'dart:io';
import 'package:flutter_test/flutter_test.dart';
import 'package:warpath_helper_ui/device_identity.dart';

void main() {
  test('migration survives relocation and conflicting legacy IDs', () {
    final dir = Directory.systemTemp.createTempSync();
    addTearDown(() => dir.deleteSync(recursive: true));
    final legacy = File('${dir.path}/device_id.txt');
    legacy.writeAsStringSync('old-123\n');
    final data = '${dir.path}/data';
    expect(resolveDeviceId(dir.path, data), 'old-123');
    legacy.writeAsStringSync('other-456');
    expect(resolveDeviceId(dir.path, data), 'old-123');
    expect(resolveDeviceId('$data/new', data), 'old-123');
  });

  test('fresh installation keeps the same ID across directories', () {
    final dir = Directory.systemTemp.createTempSync();
    addTearDown(() => dir.deleteSync(recursive: true));
    final id = resolveDeviceId('${dir.path}/a', dir.path);
    expect(id, isNotEmpty);
    expect(resolveDeviceId('${dir.path}/b', dir.path), id);
  });
}
