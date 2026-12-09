cask "openconnect-ui" do
  arch arm: "arm64", intel: "x86_64"

  version "1.2.3"
  sha256 arm:   "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
         intel: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"

  on_arm do
    depends_on macos: :sonoma
  end
  on_intel do
    depends_on macos: :sequoia
  end

  url "https://github.com/ofsazib/openconnect-ui/releases/download/v#{version}/OpenConnect-UI-#{version}-#{arch}.zip"
  name "OpenConnect UI"
  desc "Menu-bar app for OpenConnect VPN connections"
  homepage "https://github.com/ofsazib/openconnect-ui"

  livecheck do
    url :url
    strategy :github_latest
  end

  app "OpenConnect UI.app"

  postflight_steps do
    remove "{{temp}}/ocui-helper-installed"
    run "/usr/bin/xattr", args: ["-dr", "com.apple.quarantine", "{{appdir}}/OpenConnect UI.app"]
    if_path_exists "{{appdir}}/OpenConnect UI.app/Contents/Resources/helper/install.sh" do
      run "{{appdir}}/OpenConnect UI.app/Contents/Resources/helper/install.sh",
          sudo:         true,
          must_succeed: false,
          stdout_path:  "{{temp}}/ocui-helper-installed"
    end
    if_path_exists "{{temp}}/ocui-helper-installed" do
      run "/bin/echo", args: ["OpenConnect UI: Helper installed."], print_stdout: true
    end
    unless_path_exists "{{temp}}/ocui-helper-installed" do
      run "/bin/echo",
          args:         ["OpenConnect UI: Helper not installed; " \
                         "the app will ask for your administrator password at next launch."],
          print_stdout: true
    end
    remove "{{temp}}/ocui-helper-installed"
  end

  uninstall launchctl: "dev.ofsazib.openconnect-ui.helper",
            quit:      "dev.ofsazib.openconnect-ui",
            script:    {
              executable: "#{appdir}/OpenConnect UI.app/Contents/Resources/helper/uninstall.sh",
              sudo:       true,
            }

  zap script: {
        executable: "/bin/sh",
        args:       [
          "-c",
          "i=0; while [ $i -lt 500 ] && /usr/bin/security delete-generic-password " \
          "-s dev.ofsazib.openconnect-ui >/dev/null 2>&1; do i=$((i+1)); done",
        ],
      },
      trash:  [
        "~/Library/Application Support/dev.ofsazib.openconnect-ui",
        "~/Library/Caches/dev.ofsazib.openconnect-ui",
        "~/Library/HTTPStorages/dev.ofsazib.openconnect-ui",
        "~/Library/Logs/dev.ofsazib.openconnect-ui",
        "~/Library/Preferences/dev.ofsazib.openconnect-ui.plist",
        "~/Library/Saved Application State/dev.ofsazib.openconnect-ui.savedState",
      ]
end
