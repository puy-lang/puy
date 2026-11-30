program DumpTransferableException;

// The mark of a transferable exception class in the `.type` dump (isolates.md 7.4,
// bytecode.md 3.2): `EGood` has only transferable fields, `EBad` holds an object, and `EAfter`
// inherits the field of `EBad` (no mark, no warning of its own).

uses
  System.SysUtils;

type
  EGood = class(Exception)
    Code: Integer;
  end;
{$WARN non-transferable-exception OFF}
  EBad = class(Exception)
    Source: TObject;
  end;
{$WARN non-transferable-exception ON}
  EAfter = class(EBad)
    Extra: string;
  end;

begin
  try
    raise EGood.Create('good');
  except
    on E: Exception do
      WriteLn(E.Message);
  end;
  try
    raise EAfter.Create('after');
  except
    on E: Exception do
      WriteLn(E.Message);
  end;
end.
