program Main;

// What TMounts.List reads from a mountinfo, given by a file system of the program
// (docs/spec/stdlib/Puy.Containers/README.md 2.4).
uses
  Puy.Containers, Puy.Testing, System.IOUtils, System.SysUtils;

const
  Lines =
    '1 0 8:1 / / rw,relatime shared:1 - ext4 /dev/sda1 rw,errors=remount-ro'#10 +
    '2 1 0:5 /a\040b /mnt/x\011y\134z ro,nosuid - tmpfs none rw,size=1k,nosuid'#10 +
    // An overlay escapes a comma in a path, and the kernel escapes the backslash and the comma
    '3 1 0:6 / /merged rw master:1 propagate_from:2 - overlay box rw,lowerdir=/s\134:1\134\0541:/b'#10 +
    // No source
    '4 1 0:7 / /empty rw - tmpfs  ro'#10 +
    'not a mount'#10 +
    '5 1 0:8 / /日本 rw - tmpfs é rw'#10;
  Broken = '6 1 0:9 / /';

procedure Show(const Mount: TMountInfo);
begin
  WriteLn('[', Mount.Target, '] [', Mount.Source, '] [', Mount.Kind, '] [', Mount.Root, '] [',
    string.Join(' | ', Mount.Options), '] ', Mount.IsExact);
end;

begin
  var Files := TMemoryFileSystem.Create;
  Files.CreateDirectory('/proc/self', True);
  TFileSystem.Install(Files);
  // A character, a byte that is none, a character, and one that is cut
  var Bad: TBytes := [$C3, $A9, $FF, $C3, $A9, $E3, $81];
  TFile.WriteAllBytes('/proc/self/mountinfo',
    TEncoding.UTF8.GetBytes(Lines + Broken) + Bad +
    TEncoding.UTF8.GetBytes(' rw - tmpfs none rw'#10));
  for var Mount in TMounts.List do
    Show(Mount);
  TFileSystem.Uninstall;
end.
