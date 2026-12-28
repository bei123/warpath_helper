import 'dart:io';

String resolveDeviceId(String appDir, String? localData) {
  final legacy = File('$appDir/device_id.txt');
  final file = localData == null || localData.isEmpty
      ? legacy
      : File('$localData/WarpathHelper/device_id.txt');
  String read(File source) =>
      source.existsSync() ? source.readAsStringSync().trim() : '';

  final saved = read(file);
  if (saved.isNotEmpty) return saved;
  file.parent.createSync(recursive: true);
  final lock = File('${file.path}.lock').openSync(mode: FileMode.append);
  try {
    lock.lockSync(FileLock.blockingExclusive);
    final existing = read(file);
    if (existing.isNotEmpty) return existing;
    final previous = read(legacy);
    final id = previous.isNotEmpty
        ? previous
        : '${Platform.localHostname}-${DateTime.now().millisecondsSinceEpoch}';
    final tmp = File('${file.path}.$pid.tmp');
    tmp.writeAsStringSync(id, flush: true);
    tmp.renameSync(file.path);
    return id;
  } finally {
    lock.closeSync();
  }
}
