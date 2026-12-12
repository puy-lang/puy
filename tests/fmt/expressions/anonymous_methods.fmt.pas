program AnonymousMethods;
begin
  // In the arguments, the anonymous method is one item of the broken list
  TTask.Run(
    procedure
    begin
      Work;
    end
  );
  Sorted := Sort(
    Items,
    function(const Left, Right: Integer): Integer
    begin
      Result := Left - Right;
    end
  );
  // After `:=` its body is at the indentation of the line of its heading
  Callback := procedure(Value: Integer)
  var
    Doubled: Integer;
  begin
    Doubled := Value * 2;
    WriteLn(Doubled);
  end;
  // As an operand it starts on the line of the operator
  Actions := Actions + [
    procedure
    begin
      Run;
    end
  ];
end.
