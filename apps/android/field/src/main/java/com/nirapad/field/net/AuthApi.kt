package com.nirapad.field.net

import com.google.gson.annotations.SerializedName
import retrofit2.Response
import retrofit2.http.Body
import retrofit2.http.POST

data class LoginBody(val username: String, val password: String)

data class MfaBody(val code: String)

/** Native sign-in response. The token is present only when the server signs the user in. */
data class SessionResponse(
    val status: String,
    @SerializedName("account_id") val accountId: Long,
    val roles: List<String>,
    @SerializedName("csrf_token") val csrfToken: String,
    @SerializedName("expires_at") val expiresAt: Long,
    val token: String?,
)

interface AuthApi {
    @POST("v1/auth/login")
    suspend fun login(@Body body: LoginBody): Response<SessionResponse>

    @POST("v1/auth/mfa")
    suspend fun mfa(@Body body: MfaBody): Response<SessionResponse>

    @POST("v1/auth/logout")
    suspend fun logout(): Response<Unit>
}
