use std::fs;
use std::path::Path;

use crate::config::AppConfig;

pub fn write_ios_xcodeproj(ios_out: &Path, cfg: &AppConfig) -> Result<(), String> {
    let proj_dir = ios_out.join("PingNative.xcodeproj");
    let schemes_dir = proj_dir.join("xcshareddata").join("xcschemes");
    fs::create_dir_all(&schemes_dir).map_err(|e| e.to_string())?;
    fs::create_dir_all(ios_out.join("Resources").join("Fonts")).map_err(|e| e.to_string())?;
    fs::create_dir_all(ios_out.join("Resources").join("public")).map_err(|e| e.to_string())?;

    let bundle_id = cfg.bundle_id.replace('"', "");
    let test_bundle_id = format!("{bundle_id}.tests");
    let ver = cfg.version.replace('"', "");
    let build_num = cfg.version_code;
    let deploy_target = "15.0";

    let entitlements = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>keychain-access-groups</key>
    <array>
        <string>$(AppIdentifierPrefix){bundle_id}</string>
    </array>
</dict>
</plist>
"#
    );
    fs::write(ios_out.join("PingNative.entitlements"), entitlements).map_err(|e| e.to_string())?;

    let team_id = std::env::var("PINGNATIVE_IOS_TEAM_ID")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let has_team = team_id.is_some();
    let signing_block = if let Some(tid) = team_id {
        format!(
            "CODE_SIGN_STYLE = Automatic;\n\t\t\t\tDEVELOPMENT_TEAM = \"{tid}\";\n\t\t\t\tCODE_SIGN_ENTITLEMENTS = PingNative.entitlements;"
        )
    } else {
        "\"CODE_SIGNING_ALLOWED[sdk=iphoneos*]\" = NO;\n\t\t\t\t\"CODE_SIGNING_REQUIRED[sdk=iphoneos*]\" = NO;\n\t\t\t\t\"CODE_SIGN_IDENTITY[sdk=iphoneos*]\" = \"\";\n\t\t\t\t\"CODE_SIGNING_ALLOWED[sdk=iphonesimulator*]\" = YES;\n\t\t\t\t\"CODE_SIGNING_REQUIRED[sdk=iphonesimulator*]\" = YES;\n\t\t\t\t\"CODE_SIGN_IDENTITY[sdk=iphonesimulator*]\" = \"-\";\n\t\t\t\t\"CODE_SIGN_ENTITLEMENTS[sdk=iphonesimulator*]\" = PingNative.entitlements;".to_string()
    };
    let test_signing_block = if has_team {
        signing_block.clone()
    } else {
        "\"CODE_SIGNING_ALLOWED[sdk=iphoneos*]\" = NO;\n\t\t\t\t\"CODE_SIGNING_REQUIRED[sdk=iphoneos*]\" = NO;\n\t\t\t\t\"CODE_SIGN_IDENTITY[sdk=iphoneos*]\" = \"\";\n\t\t\t\t\"CODE_SIGNING_ALLOWED[sdk=iphonesimulator*]\" = YES;\n\t\t\t\t\"CODE_SIGN_IDENTITY[sdk=iphonesimulator*]\" = \"-\";".to_string()
    };

    let pbxproj = format!(
        r#"// !$*UTF8*$!
{{
	archiveVersion = 1;
	classes = {{
	}};
	objectVersion = 56;
	objects = {{

/* Begin PBXBuildFile section */
		A10000010000000000000001 /* PingNativeAppDelegate.swift in Sources */ = {{isa = PBXBuildFile; fileRef = B10000010000000000000001 /* PingNativeAppDelegate.swift */; }};
		A10000020000000000000002 /* PingNativeAppConfig.swift in Sources */ = {{isa = PBXBuildFile; fileRef = B10000020000000000000002 /* PingNativeAppConfig.swift */; }};
		A10000030000000000000003 /* PingNativeNative.swift in Sources */ = {{isa = PBXBuildFile; fileRef = B10000030000000000000003 /* PingNativeNative.swift */; }};
		A10000040000000000000004 /* PingNativeView.swift in Sources */ = {{isa = PBXBuildFile; fileRef = B10000040000000000000004 /* PingNativeView.swift */; }};
		A10000050000000000000005 /* Assets.xcassets in Resources */ = {{isa = PBXBuildFile; fileRef = B10000050000000000000005 /* Assets.xcassets */; }};
		A10000060000000000000006 /* Fonts in Resources */ = {{isa = PBXBuildFile; fileRef = B10000060000000000000006 /* Fonts */; }};
		A10000070000000000000007 /* public in Resources */ = {{isa = PBXBuildFile; fileRef = B10000070000000000000007 /* public */; }};
		A10000080000000000000008 /* PingNativeIosTests.swift in Sources */ = {{isa = PBXBuildFile; fileRef = B10000080000000000000008 /* PingNativeIosTests.swift */; }};
/* End PBXBuildFile section */

/* Begin PBXContainerItemProxy section */
		C10000010000000000000001 /* PBXContainerItemProxy */ = {{
			isa = PBXContainerItemProxy;
			containerPortal = D10000010000000000000001 /* Project object */;
			proxyType = 1;
			remoteGlobalIDString = T10000010000000000000001;
			remoteInfo = PingNative;
		}};
/* End PBXContainerItemProxy section */

/* Begin PBXFileReference section */
		B10000010000000000000001 /* PingNativeAppDelegate.swift */ = {{isa = PBXFileReference; lastKnownFileType = sourcecode.swift; path = Sources/PingNativeApp/PingNativeAppDelegate.swift; sourceTree = "<group>"; }};
		B10000020000000000000002 /* PingNativeAppConfig.swift */ = {{isa = PBXFileReference; lastKnownFileType = sourcecode.swift; path = Sources/PingNativeKit/PingNativeAppConfig.swift; sourceTree = "<group>"; }};
		B10000030000000000000003 /* PingNativeNative.swift */ = {{isa = PBXFileReference; lastKnownFileType = sourcecode.swift; path = Sources/PingNativeKit/PingNativeNative.swift; sourceTree = "<group>"; }};
		B10000040000000000000004 /* PingNativeView.swift */ = {{isa = PBXFileReference; lastKnownFileType = sourcecode.swift; path = Sources/PingNativeKit/PingNativeView.swift; sourceTree = "<group>"; }};
		B10000050000000000000005 /* Assets.xcassets */ = {{isa = PBXFileReference; lastKnownFileType = folder.assetcatalog; path = Assets.xcassets; sourceTree = "<group>"; }};
		B10000060000000000000006 /* Fonts */ = {{isa = PBXFileReference; lastKnownFileType = folder; path = Resources/Fonts; sourceTree = "<group>"; }};
		B10000070000000000000007 /* public */ = {{isa = PBXFileReference; lastKnownFileType = folder; path = Resources/public; sourceTree = "<group>"; }};
		B10000080000000000000008 /* PingNativeIosTests.swift */ = {{isa = PBXFileReference; lastKnownFileType = sourcecode.swift; path = Tests/PingNativeTests/PingNativeIosTests.swift; sourceTree = "<group>"; }};
		B10000090000000000000009 /* PingNative.app */ = {{isa = PBXFileReference; explicitFileType = wrapper.application; includeInIndex = 0; path = PingNative.app; sourceTree = BUILT_PRODUCTS_DIR; }};
		B10000100000000000000010 /* PingNativeTests.xctest */ = {{isa = PBXFileReference; explicitFileType = wrapper.cfbundle; includeInIndex = 0; path = PingNativeTests.xctest; sourceTree = BUILT_PRODUCTS_DIR; }};
		B10000110000000000000011 /* Info.plist */ = {{isa = PBXFileReference; lastKnownFileType = text.plist.xml; path = Info.plist; sourceTree = "<group>"; }};
/* End PBXFileReference section */

/* Begin PBXFrameworksBuildPhase section */
		F10000010000000000000001 /* Frameworks */ = {{
			isa = PBXFrameworksBuildPhase;
			buildActionMask = 2147483647;
			files = (
			);
			runOnlyForDeploymentPostprocessing = 0;
		}};
		F10000020000000000000002 /* Frameworks */ = {{
			isa = PBXFrameworksBuildPhase;
			buildActionMask = 2147483647;
			files = (
			);
			runOnlyForDeploymentPostprocessing = 0;
		}};
/* End PBXFrameworksBuildPhase section */

/* Begin PBXGroup section */
		G10000010000000000000001 = {{
			isa = PBXGroup;
			children = (
				B10000010000000000000001 /* PingNativeAppDelegate.swift */,
				B10000020000000000000002 /* PingNativeAppConfig.swift */,
				B10000030000000000000003 /* PingNativeNative.swift */,
				B10000040000000000000004 /* PingNativeView.swift */,
				B10000050000000000000005 /* Assets.xcassets */,
				B10000060000000000000006 /* Fonts */,
				B10000070000000000000007 /* public */,
				B10000080000000000000008 /* PingNativeIosTests.swift */,
				B10000110000000000000011 /* Info.plist */,
				G10000020000000000000002 /* Products */,
			);
			sourceTree = "<group>";
		}};
		G10000020000000000000002 /* Products */ = {{
			isa = PBXGroup;
			children = (
				B10000090000000000000009 /* PingNative.app */,
				B10000100000000000000010 /* PingNativeTests.xctest */,
			);
			name = Products;
			sourceTree = "<group>";
		}};
/* End PBXGroup section */

/* Begin PBXNativeTarget section */
		T10000010000000000000001 /* PingNative */ = {{
			isa = PBXNativeTarget;
			buildConfigurationList = L10000020000000000000002 /* Build configuration list for PBXNativeTarget "PingNative" */;
			buildPhases = (
				S10000010000000000000001 /* Sources */,
				F10000010000000000000001 /* Frameworks */,
				R10000010000000000000001 /* Resources */,
			);
			buildRules = (
			);
			dependencies = (
			);
			name = PingNative;
			productName = PingNative;
			productReference = B10000090000000000000009 /* PingNative.app */;
			productType = "com.apple.product-type.application";
		}};
		T10000020000000000000002 /* PingNativeTests */ = {{
			isa = PBXNativeTarget;
			buildConfigurationList = L10000030000000000000003 /* Build configuration list for PBXNativeTarget "PingNativeTests" */;
			buildPhases = (
				S10000020000000000000002 /* Sources */,
				F10000020000000000000002 /* Frameworks */,
			);
			buildRules = (
			);
			dependencies = (
				D20000010000000000000001 /* PBXTargetDependency */,
			);
			name = PingNativeTests;
			productName = PingNativeTests;
			productReference = B10000100000000000000010 /* PingNativeTests.xctest */;
			productType = "com.apple.product-type.bundle.unit-test";
		}};
/* End PBXNativeTarget section */

/* Begin PBXProject section */
		D10000010000000000000001 /* Project object */ = {{
			isa = PBXProject;
			attributes = {{
				BuildIndependentTargetsInParallel = 1;
				LastSwiftUpdateCheck = 1600;
				LastUpgradeCheck = 1600;
				TargetAttributes = {{
					T10000010000000000000001 = {{
						CreatedOnToolsVersion = 16.0;
					}};
					T10000020000000000000002 = {{
						CreatedOnToolsVersion = 16.0;
						TestTargetID = T10000010000000000000001;
					}};
				}};
			}};
			buildConfigurationList = L10000010000000000000001 /* Build configuration list for PBXProject "PingNative" */;
			compatibilityVersion = "Xcode 14.0";
			developmentRegion = en;
			hasScannedForEncodings = 0;
			knownRegions = (
				en,
				Base,
			);
			mainGroup = G10000010000000000000001;
			productRefGroup = G10000020000000000000002 /* Products */;
			projectDirPath = "";
			projectRoot = "";
			targets = (
				T10000010000000000000001 /* PingNative */,
				T10000020000000000000002 /* PingNativeTests */,
			);
		}};
/* End PBXProject section */

/* Begin PBXResourcesBuildPhase section */
		R10000010000000000000001 /* Resources */ = {{
			isa = PBXResourcesBuildPhase;
			buildActionMask = 2147483647;
			files = (
				A10000050000000000000005 /* Assets.xcassets in Resources */,
				A10000060000000000000006 /* Fonts in Resources */,
				A10000070000000000000007 /* public in Resources */,
			);
			runOnlyForDeploymentPostprocessing = 0;
		}};
/* End PBXResourcesBuildPhase section */

/* Begin PBXSourcesBuildPhase section */
		S10000010000000000000001 /* Sources */ = {{
			isa = PBXSourcesBuildPhase;
			buildActionMask = 2147483647;
			files = (
				A10000010000000000000001 /* PingNativeAppDelegate.swift in Sources */,
				A10000020000000000000002 /* PingNativeAppConfig.swift in Sources */,
				A10000030000000000000003 /* PingNativeNative.swift in Sources */,
				A10000040000000000000004 /* PingNativeView.swift in Sources */,
			);
			runOnlyForDeploymentPostprocessing = 0;
		}};
		S10000020000000000000002 /* Sources */ = {{
			isa = PBXSourcesBuildPhase;
			buildActionMask = 2147483647;
			files = (
				A10000080000000000000008 /* PingNativeIosTests.swift in Sources */,
			);
			runOnlyForDeploymentPostprocessing = 0;
		}};
/* End PBXSourcesBuildPhase section */

/* Begin PBXTargetDependency section */
		D20000010000000000000001 /* PBXTargetDependency */ = {{
			isa = PBXTargetDependency;
			target = T10000010000000000000001 /* PingNative */;
			targetProxy = C10000010000000000000001 /* PBXContainerItemProxy */;
		}};
/* End PBXTargetDependency section */

/* Begin XCBuildConfiguration section */
		X10000010000000000000001 /* Debug */ = {{
			isa = XCBuildConfiguration;
			buildSettings = {{
				ALWAYS_SEARCH_USER_PATHS = NO;
				CLANG_ENABLE_MODULES = YES;
				CLANG_ENABLE_OBJC_ARC = YES;
				IPHONEOS_DEPLOYMENT_TARGET = {deploy_target};
				SDKROOT = iphoneos;
				SWIFT_VERSION = 5.0;
			}};
			name = Debug;
		}};
		X10000020000000000000002 /* Release */ = {{
			isa = XCBuildConfiguration;
			buildSettings = {{
				ALWAYS_SEARCH_USER_PATHS = NO;
				CLANG_ENABLE_MODULES = YES;
				CLANG_ENABLE_OBJC_ARC = YES;
				IPHONEOS_DEPLOYMENT_TARGET = {deploy_target};
				SDKROOT = iphoneos;
				SWIFT_VERSION = 5.0;
			}};
			name = Release;
		}};
		X10000030000000000000003 /* Debug */ = {{
			isa = XCBuildConfiguration;
			buildSettings = {{
				ASSETCATALOG_COMPILER_APPICON_NAME = AppIcon;
				{signing_block}
				CURRENT_PROJECT_VERSION = {build_num};
				ENABLE_TESTABILITY = YES;
				INFOPLIST_FILE = Info.plist;
				IPHONEOS_DEPLOYMENT_TARGET = {deploy_target};
				LD_RUNPATH_SEARCH_PATHS = "$(inherited) @executable_path/Frameworks";
				"LIBRARY_SEARCH_PATHS[sdk=iphoneos*]" = "$(PROJECT_DIR)/Libs/iphoneos";
				"LIBRARY_SEARCH_PATHS[sdk=iphonesimulator*]" = "$(PROJECT_DIR)/Libs/iphonesimulator";
				MARKETING_VERSION = "{ver}";
				OTHER_LDFLAGS = "-lpingnative_app_aot";
				PRODUCT_BUNDLE_IDENTIFIER = "{bundle_id}";
				PRODUCT_NAME = PingNative;
				SWIFT_INCLUDE_PATHS = "$(PROJECT_DIR)/Sources/PingNativeBridge/include";
				SWIFT_OPTIMIZATION_LEVEL = "-Onone";
				TARGETED_DEVICE_FAMILY = "1,2";
			}};
			name = Debug;
		}};
		X10000040000000000000004 /* Release */ = {{
			isa = XCBuildConfiguration;
			buildSettings = {{
				ASSETCATALOG_COMPILER_APPICON_NAME = AppIcon;
				{signing_block}
				CURRENT_PROJECT_VERSION = {build_num};
				INFOPLIST_FILE = Info.plist;
				IPHONEOS_DEPLOYMENT_TARGET = {deploy_target};
				LD_RUNPATH_SEARCH_PATHS = "$(inherited) @executable_path/Frameworks";
				"LIBRARY_SEARCH_PATHS[sdk=iphoneos*]" = "$(PROJECT_DIR)/Libs/iphoneos";
				"LIBRARY_SEARCH_PATHS[sdk=iphonesimulator*]" = "$(PROJECT_DIR)/Libs/iphonesimulator";
				MARKETING_VERSION = "{ver}";
				OTHER_LDFLAGS = "-lpingnative_app_aot";
				PRODUCT_BUNDLE_IDENTIFIER = "{bundle_id}";
				PRODUCT_NAME = PingNative;
				SWIFT_INCLUDE_PATHS = "$(PROJECT_DIR)/Sources/PingNativeBridge/include";
				TARGETED_DEVICE_FAMILY = "1,2";
			}};
			name = Release;
		}};
		X10000050000000000000005 /* Debug */ = {{
			isa = XCBuildConfiguration;
			buildSettings = {{
				BUNDLE_LOADER = "$(TEST_HOST)";
				{test_signing_block}
				GENERATE_INFOPLIST_FILE = YES;
				IPHONEOS_DEPLOYMENT_TARGET = {deploy_target};
				LD_RUNPATH_SEARCH_PATHS = "$(inherited) @executable_path/Frameworks @loader_path/Frameworks";
				PRODUCT_BUNDLE_IDENTIFIER = "{test_bundle_id}";
				PRODUCT_NAME = "$(TARGET_NAME)";
				SWIFT_INCLUDE_PATHS = "$(PROJECT_DIR)/Sources/PingNativeBridge/include";
				TARGETED_DEVICE_FAMILY = "1,2";
				TEST_HOST = "$(BUILT_PRODUCTS_DIR)/PingNative.app/$(BUNDLE_EXECUTABLE_FOLDER_PATH)/PingNative";
			}};
			name = Debug;
		}};
		X10000060000000000000006 /* Release */ = {{
			isa = XCBuildConfiguration;
			buildSettings = {{
				BUNDLE_LOADER = "$(TEST_HOST)";
				{test_signing_block}
				GENERATE_INFOPLIST_FILE = YES;
				IPHONEOS_DEPLOYMENT_TARGET = {deploy_target};
				LD_RUNPATH_SEARCH_PATHS = "$(inherited) @executable_path/Frameworks @loader_path/Frameworks";
				PRODUCT_BUNDLE_IDENTIFIER = "{test_bundle_id}";
				PRODUCT_NAME = "$(TARGET_NAME)";
				SWIFT_INCLUDE_PATHS = "$(PROJECT_DIR)/Sources/PingNativeBridge/include";
				TARGETED_DEVICE_FAMILY = "1,2";
				TEST_HOST = "$(BUILT_PRODUCTS_DIR)/PingNative.app/$(BUNDLE_EXECUTABLE_FOLDER_PATH)/PingNative";
			}};
			name = Release;
		}};
/* End XCBuildConfiguration section */

/* Begin XCConfigurationList section */
		L10000010000000000000001 /* Build configuration list for PBXProject "PingNative" */ = {{
			isa = XCConfigurationList;
			buildConfigurations = (
				X10000010000000000000001 /* Debug */,
				X10000020000000000000002 /* Release */,
			);
			defaultConfigurationIsVisible = 0;
			defaultConfigurationName = Release;
		}};
		L10000020000000000000002 /* Build configuration list for PBXNativeTarget "PingNative" */ = {{
			isa = XCConfigurationList;
			buildConfigurations = (
				X10000030000000000000003 /* Debug */,
				X10000040000000000000004 /* Release */,
			);
			defaultConfigurationIsVisible = 0;
			defaultConfigurationName = Release;
		}};
		L10000030000000000000003 /* Build configuration list for PBXNativeTarget "PingNativeTests" */ = {{
			isa = XCConfigurationList;
			buildConfigurations = (
				X10000050000000000000005 /* Debug */,
				X10000060000000000000006 /* Release */,
			);
			defaultConfigurationIsVisible = 0;
			defaultConfigurationName = Release;
		}};
/* End XCConfigurationList section */
	}};
	rootObject = D10000010000000000000001 /* Project object */;
}}
"#
    );

    fs::write(proj_dir.join("project.pbxproj"), pbxproj).map_err(|e| e.to_string())?;

    let scheme = r#"<?xml version="1.0" encoding="UTF-8"?>
<Scheme
   LastUpgradeVersion = "1600"
   version = "1.7">
   <BuildAction
      parallelizeBuildables = "YES"
      buildImplicitDependencies = "YES">
      <BuildActionEntries>
         <BuildActionEntry
            buildForTesting = "YES"
            buildForRunning = "YES"
            buildForProfiling = "YES"
            buildForArchiving = "YES"
            buildForAnalyzing = "YES">
            <BuildableReference
               BuildableIdentifier = "primary"
               BlueprintIdentifier = "T10000010000000000000001"
               BuildableName = "PingNative.app"
               BlueprintName = "PingNative"
               ReferencedContainer = "container:PingNative.xcodeproj">
            </BuildableReference>
         </BuildActionEntry>
      </BuildActionEntries>
   </BuildAction>
   <TestAction
      buildConfiguration = "Debug"
      selectedDebuggerIdentifier = "Xcode.DebuggerFoundation.Debugger.LLDB"
      selectedLauncherIdentifier = "Xcode.DebuggerFoundation.Launcher.LLDB"
      shouldUseLaunchSchemeArgsEnv = "YES">
      <Testables>
         <TestableReference
            skipped = "NO">
            <BuildableReference
               BuildableIdentifier = "primary"
               BlueprintIdentifier = "T10000020000000000000002"
               BuildableName = "PingNativeTests.xctest"
               BlueprintName = "PingNativeTests"
               ReferencedContainer = "container:PingNative.xcodeproj">
            </BuildableReference>
         </TestableReference>
      </Testables>
   </TestAction>
   <LaunchAction
      buildConfiguration = "Debug"
      selectedDebuggerIdentifier = "Xcode.DebuggerFoundation.Debugger.LLDB"
      selectedLauncherIdentifier = "Xcode.DebuggerFoundation.Launcher.LLDB"
      launchStyle = "0"
      useCustomWorkingDirectory = "NO"
      ignoresPersistentStateOnLaunch = "NO"
      debugDocumentVersioning = "YES"
      debugServiceExtension = "internal"
      allowLocationSimulation = "YES">
      <BuildableProductRunnable
         runnableDebuggingMode = "0">
         <BuildableReference
            BuildableIdentifier = "primary"
            BlueprintIdentifier = "T10000010000000000000001"
            BuildableName = "PingNative.app"
            BlueprintName = "PingNative"
            ReferencedContainer = "container:PingNative.xcodeproj">
         </BuildableReference>
      </BuildableProductRunnable>
   </LaunchAction>
   <ArchiveAction
      buildConfiguration = "Release"
      revealArchiveInOrganizer = "YES">
   </ArchiveAction>
</Scheme>
"#;
    fs::write(schemes_dir.join("PingNative.xcscheme"), scheme).map_err(|e| e.to_string())?;
    Ok(())
}
