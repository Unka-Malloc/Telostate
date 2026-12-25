package telostate

import (
	"bufio"
	"context"
	"encoding/json"
	"errors"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"sync"
)

const Protocol = "telostate.runtime.v1"

var (
	ErrConfiguration = errors.New("telostate_configuration_invalid")
	ErrClosed        = errors.New("telostate_client_closed")
	ErrStart         = errors.New("telostate_process_start_failed")
	ErrTransport     = errors.New("telostate_transport_failed")
	ErrProtocol      = errors.New("telostate_protocol_invalid")
)

type Config struct {
	Binary   string
	Database string
	ExtraEnv []string
}

type RemoteError struct {
	Code   string `json:"code"`
	Reason string `json:"reason"`
}

func (e *RemoteError) Error() string {
	if e.Reason == "" {
		return e.Code
	}
	return e.Code + ": " + e.Reason
}

type Client struct {
	config    Config
	gate      chan struct{}
	closed    chan struct{}
	closeOnce sync.Once
	cmd       *exec.Cmd
	stdin     io.WriteCloser
	stdout    io.ReadCloser
	scanner   *bufio.Scanner
	seq       uint64
}

type requestEnvelope struct {
	Protocol string `json:"protocol"`
	ID       uint64 `json:"id"`
	Op       string `json:"op"`
	Payload  any    `json:"payload,omitempty"`
}

type responseEnvelope struct {
	Protocol string          `json:"protocol"`
	ID       uint64          `json:"id"`
	OK       bool            `json:"ok"`
	Result   json.RawMessage `json:"result"`
	Error    *RemoteError    `json:"error"`
}

type ConditionInput struct {
	ConditionID string `json:"condition_id"`
	Description string `json:"description"`
}

type CreateTriadRequest struct {
	TelosID         string           `json:"telos_id"`
	OriginSummary   string           `json:"origin_summary"`
	BaselineRef     string           `json:"baseline_ref,omitempty"`
	Invariants      []string         `json:"invariants,omitempty"`
	Objective       string           `json:"objective"`
	Conditions      []ConditionInput `json:"conditions"`
	InitialFocus    string           `json:"initial_focus,omitempty"`
	MaxWorkingSlots int              `json:"max_working_slots,omitempty"`
}

type PatchWorkingRequest struct {
	TelosID    string            `json:"telos_id"`
	Focus      *string           `json:"focus,omitempty"`
	SetBlocker **string          `json:"set_blocker,omitempty"`
	PutSlots   map[string]string `json:"put_slots,omitempty"`
	DropSlots  []string          `json:"drop_slots,omitempty"`
}

type RecordEvidenceRequest struct {
	TelosID        string `json:"telos_id"`
	ConditionID    string `json:"condition_id"`
	EvidenceRef    string `json:"evidence_ref"`
	EvidenceDigest string `json:"evidence_digest,omitempty"`
}

type TryCloseRequest struct {
	TelosID           string `json:"telos_id"`
	BaselineRegressed bool   `json:"baseline_regressed"`
}

type RewindRequest struct {
	TelosID                string `json:"telos_id"`
	Reason                 string `json:"reason"`
	ClearConditionEvidence bool   `json:"clear_condition_evidence"`
}

type AdvanceEpochRequest struct {
	TelosID           string           `json:"telos_id"`
	NewOriginSummary  string           `json:"new_origin_summary"`
	NewBaselineRef    string           `json:"new_baseline_ref,omitempty"`
	NewInvariants     []string         `json:"new_invariants,omitempty"`
	UpdatedObjective  string           `json:"updated_objective,omitempty"`
	ReplaceConditions []ConditionInput `json:"replace_conditions,omitempty"`
	CarrySlotKeys     []string         `json:"carry_slot_keys,omitempty"`
}

type CommitGenerationRequest struct {
	TelosID           string           `json:"telos_id"`
	ExpectedEpoch     uint32           `json:"expected_epoch,omitempty"`
	NewOriginSummary  string           `json:"new_origin_summary"`
	NewBaselineRef    string           `json:"new_baseline_ref,omitempty"`
	NewInvariants     []string         `json:"new_invariants,omitempty"`
	UpdatedObjective  string           `json:"updated_objective,omitempty"`
	ReplaceConditions []ConditionInput `json:"replace_conditions,omitempty"`
	CarrySlotKeys     []string         `json:"carry_slot_keys,omitempty"`
}

type RollbackGenerationRequest struct {
	TelosID                string `json:"telos_id"`
	ExpectedEpoch          uint32 `json:"expected_epoch,omitempty"`
	Reason                 string `json:"reason"`
	ClearConditionEvidence bool   `json:"clear_condition_evidence"`
}

type BeginReworkRequest struct {
	TelosID       string `json:"telos_id"`
	ExpectedEpoch uint32 `json:"expected_epoch,omitempty"`
	Focus         string `json:"focus,omitempty"`
}

type SyncActiveReworkPreconditionsRequest struct {
	TelosID       string           `json:"telos_id"`
	ExpectedEpoch uint32           `json:"expected_epoch,omitempty"`
	Preconditions []ConditionInput `json:"preconditions,omitempty"`
}

type ClosureJudgmentRequest struct {
	TelosID           string `json:"telos_id"`
	BaselineRegressed bool   `json:"baseline_regressed"`
}

type OriginState struct {
	Epoch       uint32   `json:"epoch"`
	Summary     string   `json:"summary"`
	BaselineRef string   `json:"baseline_ref"`
	Invariants  []string `json:"invariants"`
}

type WorkingState struct {
	Focus       string `json:"focus"`
	Blocker     string `json:"blocker"`
	RewindCount uint32 `json:"rewind_count"`
}

type TriadRecord struct {
	TelosID string       `json:"telos_id"`
	Status  string       `json:"status"`
	Origin  OriginState  `json:"origin"`
	Working WorkingState `json:"working"`
}

type AnchorProjection struct {
	AnchorID              string   `json:"anchor_id"`
	Epoch                 uint32   `json:"epoch"`
	Status                string   `json:"status"`
	OriginHint            string   `json:"origin_hint"`
	BaselineRef           string   `json:"baseline_ref"`
	GoalHint              string   `json:"goal_hint"`
	WorkingSummary        string   `json:"working_summary"`
	UnsatisfiedConditions []string `json:"unsatisfied_conditions"`
}

type GoalClosureJudgment struct {
	TelosID                     string   `json:"telos_id"`
	Status                      string   `json:"status"`
	Decision                    string   `json:"decision"`
	GoalClosed                  bool     `json:"goal_closed"`
	ReadyToClose                bool     `json:"ready_to_close"`
	BaselineRegressed           bool     `json:"baseline_regressed"`
	ConditionCount              uint32   `json:"condition_count"`
	SatisfiedConditionCount     uint32   `json:"satisfied_condition_count"`
	EvidenceBoundConditionCount uint32   `json:"evidence_bound_condition_count"`
	UnsatisfiedConditions       []string `json:"unsatisfied_conditions"`
	MissingEvidenceConditions   []string `json:"missing_evidence_conditions"`
}

type ObservationSnapshot struct {
	TelosID                       string   `json:"telos_id"`
	Status                        string   `json:"status"`
	GoalClosed                    bool     `json:"goal_closed"`
	CurrentEpoch                  uint32   `json:"current_epoch"`
	ArchivedEpochs                []uint32 `json:"archived_epochs"`
	ArchivedEpochCount            uint32   `json:"archived_epoch_count"`
	GenerationCount               uint32   `json:"generation_count"`
	RewindCount                   uint32   `json:"rewind_count"`
	TotalRewindCount              uint32   `json:"total_rewind_count"`
	TelosRevision                 uint32   `json:"telos_revision"`
	ConditionCount                uint32   `json:"condition_count"`
	SatisfiedConditionCount       uint32   `json:"satisfied_condition_count"`
	EvidenceBoundConditionCount   uint32   `json:"evidence_bound_condition_count"`
	UnsatisfiedConditionCount     uint32   `json:"unsatisfied_condition_count"`
	MissingEvidenceConditionCount uint32   `json:"missing_evidence_condition_count"`
	WorkingSlotCount              uint32   `json:"working_slot_count"`
	MaxWorkingSlots               uint32   `json:"max_working_slots"`
	HasBlocker                    bool     `json:"has_blocker"`
}

func Binary() string {
	if v := strings.TrimSpace(os.Getenv("TELOSTATE_BIN")); v != "" {
		return v
	}
	return "telostate"
}

func NewClient(cfg Config) (*Client, error) {
	if !filepath.IsAbs(cfg.Database) {
		return nil, ErrConfiguration
	}
	if strings.TrimSpace(cfg.Binary) == "" {
		cfg.Binary = Binary()
	}
	cmd := exec.Command(cfg.Binary, "serve", "--db", cfg.Database)
	cmd.Env = append(os.Environ(), cfg.ExtraEnv...)

	stdin, err := cmd.StdinPipe()
	if err != nil {
		return nil, ErrStart
	}
	stdout, err := cmd.StdoutPipe()
	if err != nil {
		_ = stdin.Close()
		return nil, ErrStart
	}
	if err := cmd.Start(); err != nil {
		_ = stdin.Close()
		_ = stdout.Close()
		return nil, ErrStart
	}

	sc := bufio.NewScanner(stdout)
	sc.Buffer(make([]byte, 64*1024), 8*1024*1024)

	gate := make(chan struct{}, 1)
	gate <- struct{}{}
	return &Client{
		config:  cfg,
		gate:    gate,
		closed:  make(chan struct{}),
		cmd:     cmd,
		stdin:   stdin,
		stdout:  stdout,
		scanner: sc,
	}, nil
}

func (c *Client) Close() error {
	c.closeOnce.Do(func() {
		close(c.closed)
		_ = c.stdin.Close()
		_ = c.stdout.Close()
		if c.cmd != nil && c.cmd.Process != nil {
			_ = c.cmd.Wait()
		}
	})
	return nil
}

func (c *Client) call(ctx context.Context, op string, payload any, out any) error {
	select {
	case <-c.closed:
		return ErrClosed
	case <-ctx.Done():
		return ctx.Err()
	case <-c.gate:
	}
	defer func() { c.gate <- struct{}{} }()

	select {
	case <-c.closed:
		return ErrClosed
	default:
	}

	c.seq++
	req := requestEnvelope{
		Protocol: Protocol,
		ID:       c.seq,
		Op:       op,
		Payload:  payload,
	}
	raw, err := json.Marshal(req)
	if err != nil {
		return err
	}
	raw = append(raw, '\n')
	if _, err := c.stdin.Write(raw); err != nil {
		return ErrTransport
	}
	if !c.scanner.Scan() {
		return ErrTransport
	}
	var resp responseEnvelope
	if err := json.Unmarshal(c.scanner.Bytes(), &resp); err != nil {
		return ErrProtocol
	}
	if resp.Protocol != Protocol || resp.ID != req.ID {
		return ErrProtocol
	}
	if !resp.OK {
		if resp.Error != nil {
			return resp.Error
		}
		return ErrProtocol
	}
	if out != nil && len(resp.Result) > 0 {
		return json.Unmarshal(resp.Result, out)
	}
	return nil
}

func (c *Client) CreateTriad(ctx context.Context, req CreateTriadRequest) (TriadRecord, error) {
	var out TriadRecord
	err := c.call(ctx, "create_triad", req, &out)
	return out, err
}

func (c *Client) PatchWorking(ctx context.Context, req PatchWorkingRequest) (TriadRecord, error) {
	var out TriadRecord
	err := c.call(ctx, "patch_working", req, &out)
	return out, err
}

func (c *Client) RecordEvidence(ctx context.Context, req RecordEvidenceRequest) (TriadRecord, error) {
	var out TriadRecord
	err := c.call(ctx, "record_evidence", req, &out)
	return out, err
}

func (c *Client) TryClose(ctx context.Context, req TryCloseRequest) (TriadRecord, error) {
	var out TriadRecord
	err := c.call(ctx, "try_close", req, &out)
	return out, err
}

func (c *Client) RewindToOrigin(ctx context.Context, req RewindRequest) (TriadRecord, error) {
	var out TriadRecord
	err := c.call(ctx, "rewind_to_origin", req, &out)
	return out, err
}

func (c *Client) AdvanceEpoch(ctx context.Context, req AdvanceEpochRequest) (TriadRecord, error) {
	var out TriadRecord
	err := c.call(ctx, "advance_epoch", req, &out)
	return out, err
}

func (c *Client) CommitGeneration(ctx context.Context, req CommitGenerationRequest) (TriadRecord, error) {
	var out TriadRecord
	err := c.call(ctx, "commit_generation", req, &out)
	return out, err
}

func (c *Client) RollbackGeneration(ctx context.Context, req RollbackGenerationRequest) (TriadRecord, error) {
	var out TriadRecord
	err := c.call(ctx, "rollback_generation", req, &out)
	return out, err
}

func (c *Client) BeginActiveRework(ctx context.Context, req BeginReworkRequest) (TriadRecord, error) {
	var out TriadRecord
	err := c.call(ctx, "begin_active_rework", req, &out)
	return out, err
}

func (c *Client) SyncActiveReworkPreconditions(ctx context.Context, req SyncActiveReworkPreconditionsRequest) (TriadRecord, error) {
	var out TriadRecord
	err := c.call(ctx, "sync_active_rework_preconditions", req, &out)
	return out, err
}

func (c *Client) JudgeGoalClosure(ctx context.Context, req ClosureJudgmentRequest) (GoalClosureJudgment, error) {
	var out GoalClosureJudgment
	err := c.call(ctx, "judge_goal_closure", req, &out)
	return out, err
}

func (c *Client) ExportObservationSnapshot(ctx context.Context, telosID string) (ObservationSnapshot, error) {
	var out ObservationSnapshot
	err := c.call(ctx, "export_observation_snapshot", map[string]string{"telos_id": telosID}, &out)
	return out, err
}

func (c *Client) ExportAnchor(ctx context.Context, telosID string) (AnchorProjection, error) {
	var out AnchorProjection
	err := c.call(ctx, "export_anchor", map[string]string{"telos_id": telosID}, &out)
	return out, err
}
