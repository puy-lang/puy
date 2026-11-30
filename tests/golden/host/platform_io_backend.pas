// puy-test: no-fs
program PlatformIOBackend;

// The runner's HostSet leaves the backend unspecified, as in the embedding default.
uses
  Puy.Platform;

begin
  WriteLn(TCapabilities.IOBackend);
end.
