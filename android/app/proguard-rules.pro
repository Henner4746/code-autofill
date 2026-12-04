# The app's own code uses no reflection. JNA, which the UniFFI bindings of the native library call it through,
# does: it registers the bindings' external functions by name, builds its Structure classes from their fields and
# finds the callback method of Callback interfaces by reflection.
-keep class com.sun.jna.** { *; }
-keep class * implements com.sun.jna.** { *; }
-keep class click.henrik.codeautofill.core.** { *; }
# JNA's desktop parts, never used on Android
-dontwarn java.awt.**
