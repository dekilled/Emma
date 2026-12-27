package dev.lumna.emma.core;

import org.junit.*;
import org.junit.rules.TemporaryFolder;
import java.io.*;
import java.nio.file.*;
import static org.junit.Assert.*;

public class WorkspaceTest {
    @Rule public TemporaryFolder temporary=new TemporaryFolder();
    private Workspace workspace;
    @Before public void setup() throws Exception {workspace=new Workspace(temporary.newFolder("project"));}
    @Test public void writesAndReadsNestedFiles() throws Exception {
        workspace.write("src/main.py","print('Emma')");assertEquals("print('Emma')",workspace.read("src/main.py"));
        assertTrue(workspace.files().contains("src/main.py"));
    }
    @Test public void blocksTraversalAndAbsolutePaths() throws Exception {
        for(String path:new String[]{"../secret","/etc/passwd",".","src/../../secret"}) {
            try{workspace.resolve(path);fail(path);}catch(IOException expected){ }
        }
    }
    @Test public void blocksSymlinksOutsideRoot() throws Exception {
        File outside=temporary.newFolder("outside");
        Files.createSymbolicLink(new File(workspace.root(),"escape").toPath(),outside.toPath());
        try{workspace.write("escape/secret.txt","bad");fail();}catch(IOException expected){ }
        assertFalse(new File(outside,"secret.txt").exists());
    }
    @Test public void readWriteSizeIsBounded() throws Exception {
        try{workspace.write("huge.txt",new String(new char[512001]).replace('\0','a'));fail();}catch(IOException expected){ }
    }
    @Test public void searchReturnsSourceAndRelevantChunk() throws Exception {
        workspace.write("historia/mundo.md","A cidade Aurora tem duas luas e um porto.");
        workspace.write("src/a.java","class Empty {}");
        String result=workspace.search("Aurora luas");
        assertTrue(result.contains("historia/mundo.md"));assertTrue(result.contains("duas luas"));assertFalse(result.contains("class Empty"));
    }
    @Test public void shellCapturesExitAndOutput() throws Exception {
        String result=Terminal.run("/bin/sh",workspace.root(),"printf 'teste'; exit 7",()->false);
        assertTrue(result.contains("Exit code: 7"));assertTrue(result.contains("teste"));
    }
    @Test public void shellCancellationPreventsStart() throws Exception {
        Terminal.run("/bin/sh",workspace.root(),"touch marker",()->true);
        assertFalse(new File(workspace.root(),"marker").exists());
    }
    @Test(timeout=5000) public void shellBoundsOutput() throws Exception {
        String result=Terminal.run("/bin/sh",workspace.root(),"yes teste",()->false);
        assertTrue(result.length()<34_000);assertTrue(result.contains("limitada"));
    }
}
