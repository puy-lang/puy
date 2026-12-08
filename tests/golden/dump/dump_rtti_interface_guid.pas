program DumpRttiInterfaceGuid;

// The RTTI dump shows an explicit zero GUID. The type table dump omits zero GUID bytes.

type
  IZeroGuid = interface
    ['{00000000-0000-0000-0000-000000000000}']
  end;
  IWithoutGuid = interface
  end;

var
  Obj: IInterface;
begin
  WriteLn(Obj is IZeroGuid, Obj is IWithoutGuid);
  WriteLn(Assigned(TypeInfo(IZeroGuid)), Assigned(TypeInfo(IWithoutGuid)));
end.
