# MirrorBridge ProGuard / R8 rules
-keepattributes *Annotation*, InnerClasses, Signature
-keep class com.mirrorbridge.android.protocol.** { *; }
-keepclassmembers class com.mirrorbridge.android.protocol.** { *; }
-keep class com.mirrorbridge.android.captions.LiveCaptionAccessibilityService { *; }
-keep class com.mirrorbridge.android.audio.BridgeAudioService { *; }
-dontwarn org.codehaus.mojo.animal_sniffer.IgnoreJRERequirement
-dontwarn javax.annotation.**
