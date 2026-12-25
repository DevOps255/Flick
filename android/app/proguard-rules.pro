# Preserve all attributes required by JNA reflection and UniFFI
-keepattributes *Annotation*,Signature,InnerClasses,EnclosingMethod,MethodParameters,Exceptions

# Keep Room Database entities
-keep class com.flick.app.data.db.** { *; }

# Keep ALL classes, interfaces, fields (including private/package-private like 'peer'), and methods in JNA
-keep class com.sun.jna.** { *; }
-keepclassmembers class com.sun.jna.** { *; }
-keepclassmembers class com.sun.jna.Pointer { *; }
-keepclassmembers class * { *** peer; }
-dontwarn com.sun.jna.**

# Keep ALL classes and members in UniFFI bindings
-keep class uniffi.** { *; }
-keepclassmembers class uniffi.** { *; }
-dontwarn uniffi.**

# Keep native methods
-keepclasseswithmembers class * {
    native <methods>;
}

-dontwarn java.awt.**
