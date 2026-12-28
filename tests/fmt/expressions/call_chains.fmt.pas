program CallChains;
begin
  // A chain that does not fit breaks before every `.` after the first call
  View := Grid(CustomerColumns, RowsOf(FCustomers))
      .Selected(IndexOfCode(FCustomers, FEditing))
      .Sorted(FColumn)
      .Name('Customers');
  Confined := Command.EnvClear.Env('PATH', ContainerPath)
      .Env('HOME', '/tmp')
      .Capabilities([])
      .NoNewPrivileges;
  // One that fits stays on its line
  Short := Edit(FName).Caption('Name').Required.Name('Name');
  // With one `.` after the first call, the brackets of the last call break
  Answer := THttpServerResponse.Text('added #' + IntToStr(FNotes.Count), 201).WithHeader(
    'Location',
    '/notes/1'
  );
  // An item of a chain that still does not fit breaks its own brackets
  Child(Name)
      .Stdin(TStdio.Null)
      .Env('AVeryLongVariableNameForTheChild', AnotherLongFunctionName(First, Second));
  // The rest stays on the line of the closing bracket of the first call while it fits there
  Container := TCommand.CreateRole(
    'init',
    [Work, BoolToStr(Rootless, True), BoolToStr(Image = '', True)]
  ).Stdin(TStdio.Null).Spawn;
  Container := TCommand.CreateRole(
    'init',
    [Work]
  )
      .NewNamespaces(Namespaces(Rootless))
      .Stdin(TStdio.Null)
      .Stdout(TStdio.Pipe)
      .KillOnParentExit
      .Spawn;
  // The lines of the chain are deeper than the body, and count from the line the chain starts on
  if Grid(CustomerColumns, RowsOf(FCustomers))
      .Selected(IndexOfCode(FCustomers, FEditing))
      .Sorted(FColumn)
      .IsValid then
    Save;
  Total := FirstOperandOfTheSum +
      Table(CustomerColumns, RowsOf(FCustomers))[0]
          .Selected(IndexOfCode(FCustomers, FEditing))
          .Sorted(FColumn)
          .Count;
  // An index stays with its link, and breaks inside its brackets
  Cell := Table(Rows)[
    IndexOfTheFirstSelectedRow(FCustomers),
    IndexOfTheFirstSelectedColumn(FCustomers)
  ]
      .Value
      .Text;
  Cell := Table(Rows)
      .Selected
      .Items(Kind)[
        IndexOfTheFirstSelectedRow(FCustomers),
        IndexOfTheFirstSelectedColumn(FCustomers)
      ];
  // An anonymous method takes lines of its own, so the chain breaks
  Server.Route('/')
      .Named('root')
      .Handle(
        procedure
        begin
          Run;
        end
      );
  Server.Route('/').Handle(
    procedure
    begin
      Run;
    end
  );
end.
