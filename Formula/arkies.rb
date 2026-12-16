class Arkies < Formula
  desc "Menu bar organizer with system stats and a keep-awake timer"
  homepage "https://github.com/Aj7Ay/Arkies"
  url "https://github.com/Aj7Ay/Arkies/releases/download/v0.8.0/Arkies-0.8.0.tar.gz"
  sha256 "a609aaec8363389dec8d84d29e591f96a594f9f3370a5c3a7b154ac80b9c9574"

  depends_on :macos

  def install
    prefix.install "Arkies.app"
    (bin/"arkies").write <<~SH
      #!/bin/bash
      exec /usr/bin/open "#{opt_prefix}/Arkies.app"
    SH
  end

  def caveats
    <<~EOS
      Start Arkies with:
        arkies

      It has no Dock icon; look for the bat in the menu bar. To start it at
      login, right-click the bat, choose Open Arkies, then General.

      After an upgrade, quit Arkies and run `arkies` again.
      Before you uninstall, turn off Open at login and quit Arkies.
    EOS
  end

  test do
    assert_match version.to_s, shell_output("#{prefix}/Arkies.app/Contents/MacOS/arkies --version")
  end
end
