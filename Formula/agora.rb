class Agora < Formula
  desc "Local workspace for coding agents and their human operator"
  homepage "https://github.com/dwarez/agora"
  url "git@github.com:dwarez/agora.git", using: :git, revision: "2c61783a145268bf97e76849c0b3a551adea5ed2"
  version "0.1.0-dev.2"
  license "Apache-2.0"
  head "git@github.com:dwarez/agora.git", using: :git, branch: "main"

  depends_on "node" => :build
  depends_on "rust" => :build
  depends_on arch: :arm64
  depends_on macos: :sonoma

  def install
    system "npm", "--prefix", "web", "ci", "--no-audit", "--no-fund"
    system "npm", "--prefix", "web", "run", "build"
    system "cargo", "install", *std_cargo_args, "--bin", "agora"

    system "bash", "macos/build.sh", "#{libexec}/macos/Agora.app"
    inreplace "macos/install.sh", 'cli="$HOME/.local/bin/agora"', "cli=\"#{opt_bin}/agora\""
    (libexec/"macos").install "macos/install.sh"
    (bin/"agora-menu").write <<~SH
      #!/bin/bash
      exec bash "#{opt_libexec}/macos/install.sh" "$@"
    SH
  end

  def caveats
    <<~EOS
      Run agora serve, then agora open in another terminal.
      For login startup instead, stop the foreground service and run agora-menu.
      Run agora-menu again after upgrades and restart the service from the menu.
      Before removing the formula, run agora-menu --uninstall to remove login jobs.
    EOS
  end

  test do
    assert_match "agora 0.1.0", shell_output("#{bin}/agora --version")
    system "codesign", "--verify", "--strict", libexec/"macos/Agora.app"
  end
end
