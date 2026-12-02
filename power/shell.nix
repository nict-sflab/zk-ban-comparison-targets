{ pkgs ? import <nixpkgs> {} }:
import ../../joulock-holmes/shell.nix { inherit pkgs; }
