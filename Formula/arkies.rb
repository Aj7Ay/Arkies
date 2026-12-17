class Arkies < Formula
  desc "Menu bar organizer with system stats and a keep-awake timer"
  homepage "https://github.com/Aj7Ay/Arkies"
  url "https://github.com/Aj7Ay/Arkies/releases/download/v0.9.1/Arkies-0.9.1.tar.gz"
  sha256 "1a3cece97ad4722ac18c3d508887c882bd53d2d6a4b88f839f87cd46d995681f"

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
