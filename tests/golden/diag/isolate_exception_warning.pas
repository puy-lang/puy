program IsolateExceptionWarning;

// W0028 (isolates.md 4.2): an exception class declaring a field that cannot be passed between
// isolates. A descendant is not warned again, a field of a type parameter is decided by
// instantiation, and `{$WARN non-transferable-exception OFF}` turns it off.

uses
  System.SysUtils, System.Generics.Collections;

type
  TPayload = record
    Code: Integer;
    Owner: TObject;
  end;
  EFine = class(Exception)
    Code: Integer;
    Detail: string;
    Cause: Exception;
    Path: TArray<string>;
  end;
  EWithObject = class(Exception)
    Code: Integer;
    Source: TObject;
  end;
  EWithPayload = class(EFine)
    Payload: TPayload;
  end;
  EChild = class(EWithObject)
    Extra: Integer;
  end;
  EGeneric<T> = class(Exception)
    Value: T;
    Log: TList<string>;
  end;
  EOnlyParam<T> = class(Exception)
    Value: T;
  end;
{$WARN non-transferable-exception OFF}
  EQuiet = class(Exception)
    Source: TObject;
  end;
{$WARN non-transferable-exception ON}

begin
end.
