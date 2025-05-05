Pod::Spec.new do |spec|
    spec.name                     = 'desktopApp'
    spec.version                  = '2.0'
    spec.homepage                 = 'https://github.com/Kotlin/multitarget-xcode-with-kotlin-cocoapods-sample'
    spec.source                   = { :http=> ''}
    spec.authors                  = ''
    spec.license                  = ''
    spec.summary                  = 'Kotlin CocoaPods library'
    spec.vendored_frameworks      = 'build/cocoapods/framework/desktopApp.framework'
    spec.libraries                = 'c++'
    spec.osx.deployment_target    = '10.15'
                
                
    if !Dir.exist?('build/cocoapods/framework/desktopApp.framework') || Dir.empty?('build/cocoapods/framework/desktopApp.framework')
        raise "

        Kotlin framework 'desktopApp' doesn't exist yet, so a proper Xcode project can't be generated.
        'pod install' should be executed after running ':generateDummyFramework' Gradle task:

            ./gradlew :desktopApp:generateDummyFramework

        Alternatively, proper pod installation is performed during Gradle sync in the IDE (if Podfile location is set)"
    end
                
    spec.xcconfig = {
        'ENABLE_USER_SCRIPT_SANDBOXING' => 'NO',
    }
                
    spec.pod_target_xcconfig = {
        'KOTLIN_PROJECT_PATH' => ':desktopApp',
        'PRODUCT_MODULE_NAME' => 'desktopApp',
    }
                
    spec.script_phases = [
        {
            :name => 'Build desktopApp',
            :execution_position => :before_compile,
            :shell_path => '/bin/sh',
            :script => <<-SCRIPT
                if [ "YES" = "$OVERRIDE_KOTLIN_BUILD_IDE_SUPPORTED" ]; then
                  echo "Skipping Gradle build task invocation due to OVERRIDE_KOTLIN_BUILD_IDE_SUPPORTED environment variable set to \"YES\""
                  exit 0
                fi
                set -ev
                REPO_ROOT="$PODS_TARGET_SRCROOT"
                "$REPO_ROOT/../gradlew" -p "$REPO_ROOT" $KOTLIN_PROJECT_PATH:syncFramework \
                    -Pkotlin.native.cocoapods.platform=$PLATFORM_NAME \
                    -Pkotlin.native.cocoapods.archs="$ARCHS" \
                    -Pkotlin.native.cocoapods.configuration="$CONFIGURATION"
            SCRIPT
        }
    ]
    spec.resources = ['build/compose/cocoapods/compose-resources']
end