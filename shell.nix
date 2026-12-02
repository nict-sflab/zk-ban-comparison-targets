{ pkgs ? import <nixpkgs> {} }:
pkgs.mkShell {
  inputsFrom = [ (import ./power/shell.nix { inherit pkgs; }) ];
  packages = with pkgs; [ rustc cargo go gcc gnum4 cvc4 zsh python3 ];
}
