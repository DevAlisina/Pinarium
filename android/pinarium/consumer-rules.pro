# Native method and exception names are part of the JNI binding.
-keep class io.github.devalisina.pinarium.NativeBridge { *; }
-keep class io.github.devalisina.pinarium.PinariumException { public <init>(java.lang.String); }

-keep class io.github.devalisina.pinarium.PinariumSession$HostCallback { byte[] dispatch(byte[]); }
