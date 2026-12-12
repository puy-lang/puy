program Main;

// The build information `puy run` puts in the module (docs/spec/build.md 1.4): a debug build of
// the package of puy.toml, named after the file, by this toolchain. The commit depends on the
// checkout the toolchain was built from: only its form is checked.

uses
  Puy.Runtime;

begin
  var B := TRuntime.BuildInfo;
  WriteLn('kind = ', Ord(B.Kind));
  WriteLn('package = ', B.PackageName, ' ', B.PackageVersion);
  WriteLn('program = ', B.ProgramName);
  WriteLn('toolchain = ', B.ToolchainVersion = TRuntime.Version);
  // Empty outside Git; a SHA-1 or SHA-256 hash in Git
  WriteLn('commit = ', (Length(B.ToolchainCommit) = 0) or (Length(B.ToolchainCommit) = 40) or
    (Length(B.ToolchainCommit) = 64));
  WriteLn('dirty without a commit = ', (B.ToolchainCommit = '') and B.ToolchainDirty);
end.
