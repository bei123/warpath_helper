# MySQL 8 部署

使用独立的空库和专用账号，限制在本机，授予该库 CREATE、SELECT、INSERT、UPDATE、DELETE 权限。
在 server 目录执行 npm ci --omit=dev。使用宝塔 Node 项目环境变量配置（不自动读取 .env）：

    WARPATH_STORAGE=mysql
    MYSQL_HOST=127.0.0.1
    MYSQL_PORT=3306
    MYSQL_DATABASE=warpath
    MYSQL_USER=warpath
    MYSQL_PASSWORD=在面板中填写
    LOG_DAYS=30
    ERROR_LOG_DAYS=90

停止旧进程，备份 DATA_DIR，替换服务端代码（包括 admin、device-groups.js、mysql-store.js 和锁文件），保留原 DATA_DIR 和管理员配置。单实例启动 node server.js。
首次启动在 DATA_DIR/before-mysql-时间戳 复制设备、日志及分组，事务导入三个 wh_ 表，完成后不再自动重导。不能恢复旧版已覆盖的历史。
启动时及每小时按服务端接收时间清理过期日志，每级每次最多 5000 条（包括已导入的旧日志）。核验后台设备数、日志搜索、翻页和新上报后再发客户端。
截图和题库仍走文件。普通模式不配置 WARPATH_STORAGE 即使用 JSON；选 mysql 后连接失败不自动降级。

回退：停服并备份 MySQL，设置 WARPATH_STORAGE=json，重启。文件停留在切换前，不会同步切换后的数据，恢复 MySQL 前需核对两边新增记录。
测试：node --test test/*.test.js。仅在独立的可丢弃测试库设置 WARPATH_TEST_DB=warpath_test_local 和相应连接环境变量启用集成测试，会建表、写入和执行保留策略。
