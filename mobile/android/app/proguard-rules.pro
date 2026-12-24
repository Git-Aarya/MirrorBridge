# MirrorBridge ProGuard / R8 rules
-keepattributes *Annotation*, InnerClasses
-keep class com.mirrorbridge.android.protocol.** { *; }
-keepclassmembers class com.mirrorbridge.android.protocol.** { *; }
