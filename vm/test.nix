# Automated end-to-end test: a minimal NixOS VM (no Plasma session) runs vm/headless-scenario.sh
# on a headless KWin with two virtual outputs and checks every step.
#   nix-build vm/test.nix
{ pkgs ? import <nixpkgs> { config.allowUnfree = true; } }:

let
  fractal = pkgs.callPackage ../nix/package.nix { };
in
pkgs.testers.runNixOSTest {
  name = "kwin-fractal";

  nodes.machine = { pkgs, ... }: {
    virtualisation.memorySize = 4096;
    virtualisation.cores = 4;
    hardware.graphics.enable = true; # llvmpipe: KWin needs OpenGL for the effect
    users.users.test.isNormalUser = true;
    environment.systemPackages = [ fractal pkgs.jq pkgs.gdb ] ++ (with pkgs.kdePackages; [
      kwin
      konsole
      kcalc
      kirigami
      breeze-icons
    ]);
    environment.etc."xdg/kwinrc".text = ''
      [Plugins]
      kwin_effect_fractalEnabled=true
    '';
  };

  testScript = ''
    import json

    machine.wait_for_unit("multi-user.target")
    machine.copy_from_host("${./headless-scenario.sh}", "/tmp/scenario.sh")
    status, out = machine.execute("su - test -c 'bash /tmp/scenario.sh'")
    if status != 0:
        _, bt = machine.execute("coredumpctl debug --debugger=gdb -A '-batch -ex bt' 2>&1 | grep -E '^#' | head -30")
        print("--- backtrace\n" + bt)
        raise Exception("scenario failed")
    steps = {}
    for line in out.splitlines():
        name, _, payload = line.partition(" ")
        if payload.startswith("{"):
            steps[name] = json.loads(payload)["windows"]
    print(json.dumps(steps, indent=1))

    W = 1280  # each virtual output is 1280×800, side by side

    def by(step, cls, n=0):
        return [w for w in steps[step] if w["class"].endswith(cls)][n]

    def on_left(w):
        return w["frame"][0] < W

    def overlap(a, b):
        ax, ay, aw, ah = a["frame"]
        bx, by_, bw, bh = b["frame"]
        return ax < bx + bw and bx < ax + aw and ay < by_ + bh and by_ < ay + ah

    # Two windows dock side by side (or stacked) on the first output, without overlapping.
    two = steps["two-windows"]
    assert len(two) == 2 and all(w["mode"] == 0 and on_left(w) for w in two), two
    assert not overlap(two[0], two[1]), two

    # Sent to the second output, kcalc docks there; konsole gets its space back.
    kcalc = by("sent-right", "kcalc")
    assert kcalc["mode"] == 0 and kcalc["frame"][0] >= W, kcalc
    assert by("sent-right", "konsole")["frame"][3] > 700, steps["sent-right"]

    # Framing the newest window on the right: it fills that output, kcalc parks, the left is untouched.
    framed = steps["framed"]
    right = [w for w in framed if w["mode"] == 0 and not on_left(w)]
    assert len(right) == 1 and right[0]["frame"][2] > 1200, framed
    assert by("framed", "kcalc")["mode"] == 3, framed
    left_before = [w for w in steps["third-window"] if on_left(w)]
    left_after = [w for w in framed if on_left(w)]
    assert left_before == left_after, (left_before, left_after)

    # Reloading the plugin (as a KWin restart does) brings back the same layout and camera.
    # (Parked windows keep whatever size they had; only where visible windows are matters.)
    def visible(step):
        return [(w["class"], w["mode"], w["frame"] if w["mode"] != 3 else None) for w in steps[step]]
    assert visible("reloaded") == visible("framed"), (steps["reloaded"], framed)

    # Float all: back to a normal desktop, every window floating on its own output.
    assert all(w["mode"] == 4 for w in steps["floated"]), steps["floated"]
    assert sum(on_left(w) for w in steps["floated"]) == 1, steps["floated"]
  '';
}
