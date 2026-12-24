# Keep Xposed entry point and hook classes intact
-keep class com.mirrorbridge.lsposed.MirrorBridgeModule { *; }
-keep class com.mirrorbridge.lsposed.hooks.** { *; }
-dontwarn de.robv.android.xposed.**
