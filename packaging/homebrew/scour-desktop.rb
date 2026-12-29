# Homebrew Cask template for `digital4you/homebrew-tap` (Casks/scour-desktop.rb)
# Update version & sha256 from SHA256SUMS.txt after publishing a GitHub Release.
cask "scour-desktop" do
  version "0.9.0"
  sha256 "REPLACE_WITH_MACOS_DMG_SHA256"

  url "https://github.com/digital4you/scour-desktop/releases/download/v#{version}/scour-desktop-#{version}-macos-arm64.dmg"
  name "Scour"
  desc "Open-source macOS antivirus and ClamAV alternative with zero cloud telemetry"
  homepage "https://digital4you.github.io/scour/"

  depends_on arch: :arm64
  depends_on macos: ">= :ventura"

  app "Scour.app"
  binary "#{appdir}/Scour.app/Contents/MacOS/scour"

  zap trash: [
    "~/Library/Application Support/scour",
    "~/Library/LaunchAgents/ch.digital4you.scour-agent.plist",
  ]
end
