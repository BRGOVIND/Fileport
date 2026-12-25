using System;
using System.IO;
using System.Windows.Forms;

internal static class DialogFixture
{
    [STAThread]
    private static int Main(string[] args)
    {
        Application.EnableVisualStyles();
        using (var dialog = new OpenFileDialog())
        {
            dialog.Title = "Quick Attach Test Picker";
            dialog.InitialDirectory = args[0];
            dialog.Multiselect = true;
            dialog.Filter = args[2] == "images"
                ? "Images (*.png;*.jpg)|*.png;*.jpg|All files (*.*)|*.*"
                : "All files (*.*)|*.*";
            if (dialog.ShowDialog() == DialogResult.OK)
                File.WriteAllLines(args[1], dialog.FileNames);
        }
        return 0;
    }
}
