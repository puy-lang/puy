program FreeAndNilOnlyReference;

// `FreeAndNil` of a `TObject` variable whose instance of a reference counted class has no other
// reference: the variable is set to `nil` and `Free` raises EInvalidOperation on the live
// instance (objects.md 3.2), which is destroyed when the routine ends, not freed by the write of
// `nil` before `Free` reads it, nor kept alive by an uncounted copy (a local variable, a global,
// an instance's field, an array element, a record's field, a `var` parameter, a captured
// variable).

uses
  System.SysUtils;

type
  TLog = class(TRefObject)
    Name: string;
    constructor Create(const AName: string);
    destructor Destroy; override;
  end;

  THolder = class
    Obj: TObject;
  end;

  TPair = record
    Obj: TObject;
  end;

var
  G: TObject;

constructor TLog.Create(const AName: string);
begin
  Name := AName;
end;

destructor TLog.Destroy;
begin
  WriteLn('destroy ', Name);
  inherited Destroy;
end;

procedure Local;
var
  O: TObject;
begin
  O := TLog.Create('local');
  try
    FreeAndNil(O);
  except
    on E: EInvalidOperation do
      WriteLn(E.ClassName, ' ', Assigned(O));
  end;
  WriteLn('local done');
end;

procedure Global;
begin
  G := TLog.Create('global');
  try
    FreeAndNil(G);
  except
    on E: EInvalidOperation do
      WriteLn(E.ClassName, ' ', Assigned(G));
  end;
  WriteLn('global done');
end;

procedure Field;
var
  H: THolder;
begin
  H := THolder.Create;
  H.Obj := TLog.Create('field');
  try
    FreeAndNil(H.Obj);
  except
    on E: EInvalidOperation do
      WriteLn(E.ClassName, ' ', Assigned(H.Obj));
  end;
  H.Free;
  WriteLn('field done');
end;

procedure Element;
var
  A: array of TObject;
begin
  SetLength(A, 1);
  A[0] := TLog.Create('element');
  try
    FreeAndNil(A[0]);
  except
    on E: EInvalidOperation do
      WriteLn(E.ClassName, ' ', Assigned(A[0]));
  end;
  WriteLn('element done');
end;

procedure RecordField;
var
  P: TPair;
begin
  P := Default(TPair);
  P.Obj := TLog.Create('record field');
  try
    FreeAndNil(P.Obj);
  except
    on E: EInvalidOperation do
      WriteLn(E.ClassName, ' ', Assigned(P.Obj));
  end;
  WriteLn('record field done');
end;

procedure FreeParam(var X: TObject);
begin
  try
    FreeAndNil(X);
  except
    on E: EInvalidOperation do
      WriteLn(E.ClassName, ' ', Assigned(X));
  end;
end;

procedure VarParam;
var
  O: TObject;
begin
  O := TLog.Create('var param');
  FreeParam(O);
  WriteLn('var param done ', Assigned(O));
end;

procedure Captured;
var
  O: TObject;
  F: TProc;
begin
  O := TLog.Create('captured');
  F := procedure
    begin
      WriteLn('captured ', Assigned(O));
    end;
  F := nil;
  try
    FreeAndNil(O);
  except
    on E: EInvalidOperation do
      WriteLn(E.ClassName, ' ', Assigned(O));
  end;
  WriteLn('captured done');
end;

procedure Plain;
var
  O: TObject;
begin
  O := THolder.Create;
  FreeAndNil(O);
  WriteLn('plain ', Assigned(O));
end;

begin
  Local;
  Global;
  Field;
  Element;
  RecordField;
  VarParam;
  Captured;
  Plain;
  WriteLn('end');
end.
