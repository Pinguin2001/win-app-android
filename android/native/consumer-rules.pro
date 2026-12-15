# JNI: native code calls ProgressListener.onProgress by name.
-keep interface dev.burrow.jni.ProgressListener { *; }
-keep class dev.burrow.jni.BurrowNative { native <methods>; }
