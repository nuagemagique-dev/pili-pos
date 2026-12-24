# R8 consumer rules, the same as those of android/pos-core.
-dontwarn java.awt.*
-keep class com.sun.jna.** { *; }
-keep class dev.nuagemagique.pilipos.waiter.core.** { *; }
-keep interface * extends com.sun.jna.Library
