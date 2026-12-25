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

func TestGenerationCustodyAndObservationSnapshotOverStdio(t *testing.T) {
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

	if _, err := client.CreateTriad(ctx, telostate.CreateTriadRequest{
		TelosID:       "goal-generation",
		OriginSummary: "commit base with passing baseline",
		BaselineRef:   "git:base",
		Objective:     "exercise generation custody",
		Conditions: []telostate.ConditionInput{
			{ConditionID: "verify", Description: "verification evidence is bound"},
		},
	}); err != nil {
		t.Fatalf("CreateTriad failed: %v", err)
	}

	if _, err := client.RollbackGeneration(ctx, telostate.RollbackGenerationRequest{
		TelosID:       "goal-generation",
		ExpectedEpoch: 1,
		Reason:        "first polluted attempt",
	}); err != nil {
		t.Fatalf("RollbackGeneration failed: %v", err)
	}
	committed, err := client.CommitGeneration(ctx, telostate.CommitGenerationRequest{
		TelosID:          "goal-generation",
		ExpectedEpoch:    1,
		NewOriginSummary: "commit next with passing baseline",
		NewBaselineRef:   "git:next",
	})
	if err != nil {
		t.Fatalf("CommitGeneration failed: %v", err)
	}
	if committed.Origin.Epoch != 2 {
		t.Fatalf("expected epoch 2, got %+v", committed.Origin)
	}

	if _, err := client.SyncActiveReworkPreconditions(ctx, telostate.SyncActiveReworkPreconditionsRequest{
		TelosID:       "goal-generation",
		ExpectedEpoch: 2,
		Preconditions: []telostate.ConditionInput{
			{ConditionID: "rework-10-1", Description: "repair blocking review finding"},
		},
	}); err != nil {
		t.Fatalf("SyncActiveReworkPreconditions failed: %v", err)
	}
	judgment, err := client.JudgeGoalClosure(ctx, telostate.ClosureJudgmentRequest{
		TelosID: "goal-generation",
	})
	if err != nil {
		t.Fatalf("JudgeGoalClosure failed: %v", err)
	}
	if judgment.Decision != "blocked" || judgment.ReadyToClose || judgment.ConditionCount != 2 {
		t.Fatalf("unexpected closure judgment: %+v", judgment)
	}
	if _, err := client.SyncActiveReworkPreconditions(ctx, telostate.SyncActiveReworkPreconditionsRequest{
		TelosID:       "goal-generation",
		ExpectedEpoch: 2,
	}); err != nil {
		t.Fatalf("clearing active rework preconditions failed: %v", err)
	}

	snapshot, err := client.ExportObservationSnapshot(ctx, "goal-generation")
	if err != nil {
		t.Fatalf("ExportObservationSnapshot failed: %v", err)
	}
	if snapshot.CurrentEpoch != 2 || snapshot.TotalRewindCount != 1 || snapshot.GoalClosed {
		t.Fatalf("unexpected observation snapshot: %+v", snapshot)
	}
	if len(snapshot.ArchivedEpochs) != 1 || snapshot.ArchivedEpochs[0] != 1 {
		t.Fatalf("unexpected archived epochs: %+v", snapshot.ArchivedEpochs)
	}
}
