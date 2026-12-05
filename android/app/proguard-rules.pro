# Keep Application, helpers, FileProvider, AppWidgetProvider, RemoteViewsService, WorkManager Workers, and BroadcastReceivers
-keep class ru.gymn19.schedulewidget.Gymn19App { *; }
-keep class ru.gymn19.schedulewidget.util.ScheduleDateHelper { *; }
-keep class ru.gymn19.schedulewidget.util.ScheduleChangeDetector { *; }
-keep class ru.gymn19.schedulewidget.util.DaySnapshot { *; }
-keep class ru.gymn19.schedulewidget.util.BackgroundSettingsHelper { *; }
-keep class ru.gymn19.schedulewidget.util.UpdateManager { *; }
-keep class ru.gymn19.schedulewidget.widget.BellNotificationHelper { *; }
-keep class ru.gymn19.schedulewidget.widget.ScheduleChangeNotifier { *; }
-keep class androidx.core.content.FileProvider { *; }
-keep class * extends android.appwidget.AppWidgetProvider { *; }
-keep class * extends android.widget.RemoteViewsService { *; }
-keep class * extends android.widget.RemoteViewsService$RemoteViewsFactory { *; }
-keep class * extends androidx.work.ListenableWorker {
    public <init>(android.content.Context, androidx.work.WorkerParameters);
}
-keep class * extends android.content.BroadcastReceiver { *; }
-keepattributes *Annotation*
