# kotlinx.serialization: keep generated serializers of Burrow's data classes.
-keepclassmembers class dev.burrow.** {
    *** Companion;
    kotlinx.serialization.KSerializer serializer(...);
}
-keep,includedescriptorclasses class dev.burrow.**$$serializer { *; }
