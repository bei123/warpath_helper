import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/material.dart';

import 'backend.dart';
import 'deck.dart';
import 'telemetry.dart';

const _bankUrl = 'https://i.dmzgame.com/warpath/wiki/json/db-dati.json';
const _learnedUrls = [
  'https://relay.2000gallery.art/warpath/learned',
];

class QuizPage extends StatefulWidget {
  const QuizPage({super.key, required this.launch});

  final BackendLaunch? launch;

  @override
  State<QuizPage> createState() => _QuizPageState();
}

class _QuizItem {
  _QuizItem({required this.id, required this.question, required this.answer, required this.version});

  final int id;
  final String question;
  final String answer;
  final String version;
}

class _QuizPageState extends State<QuizPage> {
  final _keyword = TextEditingController();
  final _runner = BackendRunner();
  List<_QuizItem> _bank = [];
  List<_QuizItem> _hits = [];
  bool _loading = false;
  bool _watching = false;
  bool _busy = false;
  bool _autoClick = true;
  String _status = '题库未加载';
  String _answer = '';
  String _choice = '';
  String _matchedQuestion = '';
  String _ocrQuestion = '';
  bool _revealed = false;
  List<String> _options = [];

  @override
  void initState() {
    super.initState();
    _keyword.addListener(_filter);
    unawaited(_loadBank());
  }

  @override
  void dispose() {
    _runner.stop();
    _keyword.dispose();
    super.dispose();
  }

  Future<void> _loadBank({bool refresh = false, bool silent = false}) async {
    if (!silent) {
      setState(() {
        _loading = true;
        _status = refresh ? '正在更新题库' : '正在加载题库';
      });
    }
    try {
      final file = _cacheFile();
      List<_QuizItem> items = [];
      final synced = await _syncBank(refresh: refresh);
      if (synced && file != null && file.existsSync()) {
        items = _decode(file.readAsStringSync());
      }
      if (items.isEmpty && file != null && file.existsSync()) {
        items = _decode(file.readAsStringSync());
      }
      final localReveals = items.where((e) => e.version == 'local-reveal').toList();
      if (items.isEmpty || (refresh && !synced)) {
        items = await _downloadOfficial();
      }
      if (!synced) {
        items = _mergeLearned(items, await _downloadLearned());
        items = _mergeLearned(items, localReveals);
      }
      if ((!synced || refresh) && file != null && items.isNotEmpty) {
        file.parent.createSync(recursive: true);
        file.writeAsStringSync(jsonEncode([
          for (final item in items)
            {
              'id': item.id,
              'version': item.version,
              'question': item.question,
              'answer': item.answer,
            }
        ]));
      }
      if (!mounted) return;
      setState(() {
        _bank = items;
        if (!silent) _status = '题库 ${items.length} 条';
        _loading = false;
      });
      _filter();
    } catch (err) {
      if (!mounted) return;
      setState(() {
        _loading = false;
        if (!silent) _status = '题库加载失败';
      });
    }
  }

  File? _cacheFile() {
    final root = widget.launch?.root.path ?? BackendRunner.locate()?.root.path;
    if (root == null) return null;
    return File('$root\\quiz_bank.json');
  }

  Future<bool> _syncBank({required bool refresh}) async {
    final launch = widget.launch ?? BackendRunner.locate();
    if (launch == null) return false;
    try {
      final result = await Process.run(
        launch.executable.path,
        [refresh ? '--quiz-update' : '--quiz-sync'],
        workingDirectory: launch.root.path,
      );
      return result.exitCode == 0;
    } catch (_) {
      return false;
    }
  }

  Future<List<_QuizItem>> _downloadOfficial() async {
    final client = HttpClient();
    try {
      final request = await client.getUrl(Uri.parse(_bankUrl)).timeout(const Duration(seconds: 30));
      final response = await request.close().timeout(const Duration(seconds: 30));
      final chunks = await response.fold<List<int>>(<int>[], (prev, chunk) => prev..addAll(chunk));
      final raw = chunks.length >= 2 && chunks[0] == 0x1f && chunks[1] == 0x8b ? gzip.decode(chunks) : chunks;
      return _decode(utf8.decode(raw));
    } finally {
      client.close(force: true);
    }
  }

  Future<List<_QuizItem>> _downloadLearned() async {
    for (final url in _learnedUrls) {
      final client = HttpClient();
      try {
        final request = await client.getUrl(Uri.parse(url)).timeout(const Duration(seconds: 8));
        final response = await request.close().timeout(const Duration(seconds: 8));
        if (response.statusCode != 200) continue;
        final body = await response.transform(utf8.decoder).join();
        final items = _decode(body);
        if (items.isNotEmpty) return items;
      } catch (_) {
        continue;
      } finally {
        client.close(force: true);
      }
    }
    return [];
  }

  List<_QuizItem> _mergeLearned(List<_QuizItem> bank, List<_QuizItem> learned) {
    final items = [...bank];
    for (final item in learned) {
      final index = items.indexWhere((entry) => entry.question == item.question);
      if (index >= 0) {
        items[index] = item;
      } else {
        items.add(item);
      }
    }
    return items;
  }

  List<_QuizItem> _decode(String body) {
    final rows = jsonDecode(body);
    if (rows is! List) return [];
    final items = <_QuizItem>[];
    for (final row in rows) {
      if (row is! Map) continue;
      final question = '${row['question'] ?? ''}'.trim();
      if (question.isEmpty || question.contains('测试标记') || question.contains('并非游戏题目')) continue;
      items.add(_QuizItem(
        id: row['id'] is int ? row['id'] as int : int.tryParse('${row['id']}') ?? 0,
        question: question,
        answer: _decodeAnswer(row['answer']),
        version: '${row['version'] ?? ''}',
      ));
    }
    return items;
  }

  String _decodeAnswer(Object? raw) {
    final text = '${raw ?? ''}'.trim();
    final serial = int.tryParse(text);
    if (serial == null || serial < 10000 || serial > 80000) return text;
    final date = DateTime(1899, 12, 30).add(Duration(days: serial));
    if (date.year < 1900 || date.year > 2100) return text;
    if (date.day == 1) return '${date.year}年${date.month}月';
    return '${date.year}年${date.month}月${date.day}日';
  }

  void _filter() {
    final key = _keyword.text.trim();
    final hits = key.isEmpty
        ? _bank.take(10).toList()
        : _bank.where((item) => item.question.contains(key) || item.answer.contains(key)).take(40).toList();
    setState(() => _hits = hits);
  }

  Future<void> _recognize({required bool watch}) async {
    final launch = widget.launch ?? BackendRunner.locate();
    if (launch == null) {
      setState(() => _status = '未找到后端程序');
      return;
    }
    if (_runner.running) {
      await _runner.stop();
    }
    setState(() {
      _busy = true;
      _watching = watch;
      _status = watch ? '抢答中' : '正在识别';
    });
    try {
      await _runner.start(
        launch: launch,
        args: [
          if (watch) '--quiz-loop' else '--quiz',
          if (_autoClick) '--quiz-click',
        ],
        onLine: _onLine,
        onExit: (code) {
          if (!mounted) return;
          setState(() {
            _busy = false;
            _watching = false;
            if (_status == '抢答中' || _status == '正在识别') {
              _status = code == 0 ? '识别结束' : '识别失败 ($code)';
            }
          });
        },
      );
    } catch (err) {
      if (!mounted) return;
      setState(() {
        _busy = false;
        _watching = false;
        _status = '启动失败';
      });
    }
  }

  void _onLine(String line) {
    AppLog.add(line);
    if (!line.startsWith('QUIZ ')) {
      final text = line.trim();
      if (text.isEmpty || text.startsWith('题库 ') || text.startsWith('已更新题库') || text.startsWith('开始识别')) {
        return;
      }
      if (text.startsWith('note: run with') || text.startsWith('stack backtrace:')) {
        return;
      }
      if (text.startsWith('已把揭晓答案写入题库') || text.startsWith('已用揭晓答案更新题库')) {
        unawaited(_loadBank(silent: true));
      }
      if (!mounted) return;
      setState(() => _status = text);
      return;
    }
    try {
      final row = jsonDecode(line.substring(5));
      if (row is! Map) return;
      final options = row['options'];
      setState(() {
        _answer = '${row['answer'] ?? ''}';
        _choice = '${row['choice'] ?? ''}';
        _matchedQuestion = '${row['question'] ?? ''}';
        _ocrQuestion = '${row['ocr_question'] ?? ''}';
        _revealed = row['revealed'] == true;
        _options = options is List ? options.map((item) => '$item').toList() : [];
        _status = _revealed ? '已记录揭晓答案' : (_answer.isEmpty ? '没有匹配到题库，等倒计时结束后会记下正确答案' : '已匹配');
      });
    } catch (_) {}
  }

  Future<void> _stop() async {
    setState(() => _status = '正在停止');
    await _runner.stop();
  }

  @override
  Widget build(BuildContext context) {
    return Row(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        SizedBox(width: 460, child: _searchPane()),
        const SizedBox(width: 16),
        Expanded(child: _answerPane()),
      ],
    );
  }

  Widget _searchPane() {
    return DecoratedBox(
      decoration: BoxDecoration(
        color: Deck.panel,
        borderRadius: BorderRadius.circular(16),
        border: Border.all(color: Deck.line),
      ),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(18, 14, 18, 14),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Row(
              children: [
                const Text('题库',
                    style:
                        TextStyle(color: Deck.accent, fontSize: 12, fontWeight: FontWeight.w700, letterSpacing: 1.1)),
                const SizedBox(width: 14),
                Expanded(
                    child: Tooltip(
                        message: _status,
                        child: Text(_status,
                            overflow: TextOverflow.ellipsis, style: const TextStyle(color: Deck.muted, fontSize: 12)))),
                TextButton.icon(
                    icon: const Icon(Icons.sync, size: 16),
                    onPressed: _loading ? null : () => _loadBank(refresh: true),
                    label: Text(_loading ? '更新中…' : '更新题库')),
              ],
            ),
            const SizedBox(height: 10),
            TextField(
                controller: _keyword,
                decoration: InputDecoration(
                  hintText: '搜索题目或答案',
                  prefixIcon: const Icon(Icons.search, color: Deck.muted, size: 18),
                  suffixIcon: _keyword.text.isEmpty
                      ? null
                      : IconButton(tooltip: '清除搜索', icon: const Icon(Icons.close, size: 18), onPressed: _keyword.clear),
                )),
            const SizedBox(height: 12),
            Expanded(
              child: _hits.isEmpty
                  ? const Center(child: Text('没有匹配', style: TextStyle(color: Deck.muted)))
                  : ListView.separated(
                      itemCount: _hits.length,
                      separatorBuilder: (_, __) => const Divider(color: Deck.line, height: 1),
                      itemBuilder: (context, index) {
                        final item = _hits[index];
                        return ListTile(
                          contentPadding: EdgeInsets.zero,
                          title:
                              Text(item.question, style: const TextStyle(color: Deck.text, fontSize: 13, height: 1.35)),
                          subtitle: Padding(
                            padding: const EdgeInsets.only(top: 4),
                            child: Text('答案：${item.answer}',
                                style: const TextStyle(color: Deck.accent, fontSize: 13, fontWeight: FontWeight.w700)),
                          ),
                          onTap: () {
                            setState(() {
                              _answer = item.answer;
                              _choice = '';
                              _matchedQuestion = item.question;
                              _ocrQuestion = '';
                              _revealed = false;
                              _options = [];
                              _status = '手动选中';
                            });
                          },
                        );
                      },
                    ),
            ),
          ],
        ),
      ),
    );
  }

  Widget _answerPane() {
    final labels = ['A', 'B', 'C', 'D'];
    return DecoratedBox(
      decoration: BoxDecoration(
        color: Deck.panel,
        borderRadius: BorderRadius.circular(16),
        border: Border.all(color: Deck.line),
      ),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(22, 18, 22, 18),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (_matchedQuestion.isEmpty && _ocrQuestion.isEmpty && _answer.isEmpty && _options.isEmpty)
              Expanded(
                  child: Center(
                      child: SingleChildScrollView(
                          child: ConstrainedBox(
                              constraints: const BoxConstraints(maxWidth: 360),
                              child: Column(mainAxisSize: MainAxisSize.min, children: [
                                Container(
                                    padding: const EdgeInsets.all(20),
                                    decoration: const BoxDecoration(shape: BoxShape.circle, color: Deck.active),
                                    child: Icon(_watching ? Icons.radar : Icons.document_scanner_outlined,
                                        size: 38, color: Deck.accent)),
                                const SizedBox(height: 20),
                                Text(_watching ? '正在等待题目' : '等待选择题目',
                                    style: const TextStyle(fontSize: 20, fontWeight: FontWeight.w600)),
                                const SizedBox(height: 12),
                                const Text('从左侧题库选择题目，或在游戏答题界面点击「识别一次」。',
                                    textAlign: TextAlign.center, style: TextStyle(color: Deck.muted, height: 1.7)),
                                const SizedBox(height: 12),
                                const Text('持续抢答时，未收录的题目会在倒计时结束后记下揭晓答案。',
                                    textAlign: TextAlign.center, style: TextStyle(color: Deck.muted, height: 1.7)),
                              ])))))
            else
              Expanded(
                  child: SingleChildScrollView(
                      child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                const Text('当前题目',
                    style:
                        TextStyle(color: Deck.accent, fontSize: 12, fontWeight: FontWeight.w700, letterSpacing: 1.1)),
                const SizedBox(height: 12),
                Text(
                  _matchedQuestion.isEmpty ? _ocrQuestion : _matchedQuestion,
                  style: const TextStyle(color: Deck.text, fontSize: 16, height: 1.4, fontWeight: FontWeight.w600),
                ),
                const SizedBox(height: 18),
                Text(
                  _answer.isEmpty ? '等待答案' : _answer,
                  style: TextStyle(
                      color: _answer.isEmpty ? Deck.muted : Deck.good,
                      fontSize: _answer.isEmpty ? 16 : 26,
                      fontWeight: FontWeight.w700),
                ),
                if (_choice.isNotEmpty)
                  Padding(
                    padding: const EdgeInsets.only(top: 6),
                    child: Text('选 $_choice',
                        style: const TextStyle(color: Deck.accent, fontSize: 22, fontWeight: FontWeight.w800)),
                  ),
                const SizedBox(height: 16),
                if (_options.isNotEmpty)
                  ...List.generate(_options.length, (index) {
                    final label = index < labels.length ? labels[index] : '$index';
                    final selected = label == _choice;
                    return Container(
                      margin: const EdgeInsets.only(bottom: 8),
                      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 10),
                      decoration: BoxDecoration(
                        color: selected ? Deck.active : Deck.field,
                        borderRadius: BorderRadius.circular(10),
                        border: Border.all(color: selected ? Deck.accent : Deck.line),
                      ),
                      child: Text('$label  ${_options[index]}',
                          style: TextStyle(
                              color: selected ? Deck.accent : Deck.text,
                              fontWeight: selected ? FontWeight.w700 : FontWeight.w500)),
                    );
                  }),
              ]))),
            const Divider(color: Deck.line),
            SwitchListTile(
              contentPadding: EdgeInsets.zero,
              title: const Text('自动点击答案', style: TextStyle(color: Deck.text, fontSize: 13)),
              subtitle: const Text('匹配成功后点击游戏里的对应选项', style: TextStyle(color: Deck.muted, fontSize: 12)),
              value: _autoClick,
              activeColor: Deck.accent,
              onChanged: _busy ? null : (value) => setState(() => _autoClick = value),
            ),
            const SizedBox(height: 8),
            Row(
              children: [
                Expanded(
                  child: _button('识别一次', Icons.center_focus_strong, _busy ? null : () => _recognize(watch: false)),
                ),
                const SizedBox(width: 10),
                Expanded(
                  child: _button(_watching ? '停止' : '开始抢答', _watching ? Icons.stop : Icons.play_arrow,
                      _watching ? _stop : (_busy ? null : () => _recognize(watch: true)),
                      filled: true, color: _watching ? Deck.danger : Deck.accent),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }

  Widget _button(String label, IconData icon, VoidCallback? onPressed, {bool filled = false, Color? color}) {
    return SizedBox(
      height: 42,
      child: FilledButton.icon(
        onPressed: onPressed,
        icon: Icon(icon, size: 18),
        label: Text(label),
        style: FilledButton.styleFrom(
          backgroundColor: filled ? (color ?? Deck.accent) : Deck.field,
          foregroundColor: filled ? Deck.ink : Deck.text,
          disabledBackgroundColor: Deck.field,
          disabledForegroundColor: Deck.muted,
          elevation: 0,
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(10),
            side: filled ? BorderSide.none : const BorderSide(color: Deck.line),
          ),
        ),
      ),
    );
  }
}
