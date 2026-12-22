package telostate_test

import (
	"context"
	"errors"
	"os"
	"path/filepath"
	"testing"

	telostate "github.com/Unka-Malloc/Telostate/sdk/go"
)

func testBinary(t *testing.T) string {
	t.Helper()
	if v := os.Getenv("TELOSTATE_TEST_BIN"); v != "" {
		return v
	}
	t.Fatal("TELOSTATE_TEST_BIN not set; run scripts/verify.sh to build and test the runtime")
	return ""
}

func TestTriadLifecycleOverStdio(t *testing.T) {
	ctx := context.Background()
	bin := testBinary(t)
	dbPath := filepath.Join(t.TempDir(), "telostate.sqlite")

	client, err := telostate.NewClient(telostate.Config{
		Binary:   bin,
		Database: dbPath,
	})
	if err != nil {
		t.Fatalf("NewClient failed: %v", err)
	}
	defer client.Close()

	rec, err := client.CreateTriad(ctx, telostate.CreateTriadRequest{
		TelosID:       "goal-1",
		OriginSummary: "commit a1b2c3 with passing baseline",
		BaselineRef:   "git:a1b2c3",
		Invariants:    []string{"tests_green"},
		Objective:     "deliver unified runtime assembly",
		Conditions: []telostate.ConditionInput{
			{ConditionID: "verify", Description: "verify script passes"},
		},
	})
	if err != nil {
		t.Fatalf("CreateTriad failed: %v", err)
	}
	if rec.Origin.Epoch != 1 || rec.Status != "active" {
		t.Fatalf("unexpected initial triad: %+v", rec)
	}

	if _, err := client.PatchWorking(ctx, telostate.PatchWorkingRequest{
		TelosID:  "goal-1",
		PutSlots: map[string]string{"step": "wiring stdio"},
	}); err != nil {
		t.Fatalf("PatchWorking failed: %v", err)
	}

	anchor, err := client.ExportAnchor(ctx, "goal-1")
	if err != nil {
		t.Fatalf("ExportAnchor failed: %v", err)
	}
	if anchor.GoalHint != "deliver unified runtime assembly" || len(anchor.UnsatisfiedConditions) != 1 {
		t.Fatalf("unexpected anchor projection: %+v", anchor)
	}

	assertRefusal := func(regressed bool, code string) {
		t.Helper()
		_, err := client.TryClose(ctx, telostate.TryCloseRequest{
			TelosID:           "goal-1",
			BaselineRegressed: regressed,
		})
		var remote *telostate.RemoteError
		if !errors.As(err, &remote) || remote.Code != code {
			t.Fatalf("expected %s, got %v", code, err)
		}
	}
	assertRefusal(false, "unsatisfied_conditions")

	if _, err := client.RecordEvidence(ctx, telostate.RecordEvidenceRequest{
		TelosID:        "goal-1",
		ConditionID:    "verify",
		EvidenceRef:    "verify/goal-1-a1b2c3.json",
		EvidenceDigest: "sha256:abcd",
	}); err != nil {
		t.Fatalf("RecordEvidence failed: %v", err)
	}

	assertRefusal(true, "baseline_regression")
	closed, err := client.TryClose(ctx, telostate.TryCloseRequest{
		TelosID:           "goal-1",
		BaselineRegressed: false,
	})
	if err != nil {
		t.Fatalf("TryClose failed: %v", err)
	}
	if closed.Status != "closed" {
		t.Fatalf("expected closed, got %s", closed.Status)
	}
}
