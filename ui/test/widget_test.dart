import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:warpath_helper_ui/main.dart';

void main() {
  testWidgets('control panel shows start actions', (tester) async {
    tester.view.physicalSize = const Size(1340, 900);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    await tester.pumpWidget(const WarpathApp());
    expect(find.text('战火勋章助手'), findsOneWidget);
    expect(find.text('开始'), findsOneWidget);
    expect(find.text('样例识别'), findsOneWidget);
    expect(find.text('指定轮数'), findsOneWidget);
    expect(find.text('复制全部'), findsOneWidget);
    expect(find.text('海军行动'), findsOneWidget);
    expect(find.text('数据分析'), findsOneWidget);
    expect(find.text('联盟竞答'), findsOneWidget);
    expect(find.text('蛋糕冲分'), findsOneWidget);
    expect(find.textContaining('检查'), findsOneWidget);

    await tester.tap(find.text('数据分析'));
    await tester.pumpAndSettle();
    expect(find.text('分析模式'), findsOneWidget);
    expect(find.text('单个公会'), findsOneWidget);
    expect(find.text('多个公会'), findsOneWidget);
    expect(find.text('全服联盟'), findsOneWidget);
    expect(find.text('赛季战场'), findsOneWidget);
    expect(find.text('开始分析'), findsOneWidget);
    expect(find.text('分析日志'), findsOneWidget);
    expect(find.text('成员名单日期'), findsOneWidget);
    expect(find.text('开始日期'), findsOneWidget);
    expect(find.text('结束日期'), findsOneWidget);
    expect(find.byIcon(Icons.calendar_month), findsNWidgets(3));

    await tester.tap(find.byIcon(Icons.calendar_month).first);
    await tester.pumpAndSettle();
    expect(find.text('选择日期'), findsOneWidget);
    expect(find.text('确定'), findsOneWidget);
    await tester.tap(find.text('取消'));
    await tester.pumpAndSettle();

    await tester.tap(find.text('全服联盟'));
    await tester.pumpAndSettle();
    expect(find.text('获取全服联盟数据'), findsOneWidget);

    await tester.tap(find.text('联盟竞答'));
    await tester.pump();
    expect(find.text('题库'), findsOneWidget);
    expect(find.text('识别一次'), findsOneWidget);
    expect(find.text('开始抢答'), findsOneWidget);
    expect(find.text('自动点击答案'), findsOneWidget);
    expect(find.textContaining('倒计时结束后记下揭晓答案'), findsOneWidget);

    await tester.tap(find.text('蛋糕冲分'));
    await tester.pump();
    expect(find.text('框选游戏区域'), findsOneWidget);
    expect(find.text('开始检测'), findsOneWidget);
    expect(find.text('开始点击'), findsOneWidget);
    expect(find.text('截取高价值'), findsOneWidget);
  });
  testWidgets('compact workspace keeps form and filter across navigation', (tester) async {
    tester.view.physicalSize = const Size(1080, 690);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    await tester.pumpWidget(const WarpathApp());
    expect(find.text('海军训练与进攻'), findsOneWidget);
    await tester.enterText(find.widgetWithText(TextField, '筛选日志'), 'no_such_log');
    await tester.pump();
    expect(find.text('没有匹配的日志'), findsOneWidget);
    await tester.tap(find.text('暂停跟随'));
    await tester.pump();
    for (final icon in [
      Icons.query_stats_rounded,
      Icons.quiz_outlined,
      Icons.cake_outlined,
      Icons.directions_boat_outlined
    ]) {
      await tester.tap(find.byIcon(icon).first);
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
    }
    expect(find.text('跟随最新'), findsOneWidget);
    expect(find.text('no_such_log'), findsOneWidget);
    await tester.tap(find.byTooltip('取消筛选'));
    await tester.pumpAndSettle();
    expect(find.text('复制全部'), findsOneWidget);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.digit4);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pumpAndSettle();
    expect(find.text('蛋糕冲分助手'), findsOneWidget);
  });
}
