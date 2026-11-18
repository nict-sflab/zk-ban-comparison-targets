{ pkgs ? import <nixpkgs> {} }:
pkgs.mkShell {
  packages = with pkgs; [ xonsh openssh android-tools perfetto.tools ];
}
