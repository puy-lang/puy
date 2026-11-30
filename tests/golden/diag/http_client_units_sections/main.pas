// The E3023 fix leaves out the units of an earlier `uses` and those its E3023 items are to
// become: the `implementation` section of Client does not name `Puy.Net.HttpClient` again, and
// Plain's only item gets no fix (removing it would leave an empty `uses`).
uses Client, Plain;
WriteLn(Fetch);
