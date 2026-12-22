package com.nirapad.field.net

import com.google.gson.annotations.SerializedName
import retrofit2.http.Body
import retrofit2.http.GET
import retrofit2.http.POST
import retrofit2.http.Path

data class FieldTask(
    val id: Long,
    @SerializedName("unit_id") val unitId: Long,
    @SerializedName("assignee_id") val assigneeId: Long,
    @SerializedName("supervisor_id") val supervisorId: Long,
    val title: String,
    val instructions: String,
    val priority: String,
    val status: String,
    @SerializedName("schema_version") val schemaVersion: Long,
    @SerializedName("evidence_required") val evidenceRequired: Boolean,
    @SerializedName("due_at") val dueAt: Long?,
)

data class TaskListResponse(val tasks: List<FieldTask>)
data class TaskResponse(val task: FieldTask)
data class TaskActionRequest(val action: String, val reason: String = "")

interface TaskApi {
    @GET("v1/field/tasks")
    suspend fun list(): TaskListResponse

    @POST("v1/field/tasks/{id}/action")
    suspend fun action(
        @Path("id") id: Long,
        @Body body: TaskActionRequest,
    ): TaskResponse
}
