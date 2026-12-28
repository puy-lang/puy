// puy-test: test-fs, skip-web
program FileStreamExclusive;

// TFileStream.Create with fmCreate or fmExclusive creates a file only if nothing is there yet:
// it refuses an existing file and leaves its contents as they are.

uses
  System.SysUtils, System.Classes;

const
  Name = 'puy_exclusive.tmp';

var
  S: TFileStream;
begin
  DeleteFile(Name);
  WriteLn('flag: ', fmExclusive);
  S := TFileStream.Create(Name, fmCreate or fmExclusive);
  WriteLn('created: ', S.Size);
  S.Size := 3;
  {$IFDEF PUY}
  S.Close;
  {$ELSE}
  S.Free;
  {$ENDIF}
  try
    S := TFileStream.Create(Name, fmCreate or fmExclusive);
    WriteLn('created again');
  except
    on E: EFCreateError do
      WriteLn('refused: ', E.ClassName);
  end;
  S := TFileStream.Create(Name, fmOpenRead);
  WriteLn('kept: ', S.Size);
  {$IFDEF PUY}
  S.Close;
  {$ELSE}
  S.Free;
  {$ENDIF}
  WriteLn(DeleteFile(Name));
end.
