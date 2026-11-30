unit LongFini;

interface

uses
  System.SysUtils;

implementation

finalization
  WriteLn('fini starts');
  Sleep(4000);
  WriteLn('fini ends');
end.
